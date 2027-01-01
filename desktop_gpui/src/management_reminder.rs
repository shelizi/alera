//! What a message that Alera sent to a Bot is about, so the chat can name it
//! without showing its words. Mirrors `management_reminder.dart`.
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ReminderItem {
    pub kind: &'static str,
    pub agent: Option<String>,
    pub title: Option<String>,
    /// The open todos.
    pub count: Option<u64>,
    /// What is left of a quota, such as `25%`.
    pub remaining: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Reminder {
    /// Never empty.
    pub items: Vec<ReminderItem>,
    /// When Alera sent it, as RFC 3339. An earlier Host did not say.
    pub at: Option<String>,
}

/// The kinds that only remind and report nothing.
const ROUTINE: [&str; 9] = [
    "unaccepted",
    "longRunning",
    "shared",
    "timer",
    "todo",
    "idle",
    "quota",
    "autoCheck",
    "background",
];
const REPORTING: [&str; 15] = [
    "report",
    "reply",
    "needsYou",
    "check",
    "failed",
    "stopped",
    "uncertain",
    "undelivered",
    "stalled",
    "quotaPaused",
    "remoteWork",
    "peerWork",
    "typed",
    "terminalAnswer",
    "unconfirmedInput",
];

impl ReminderItem {
    fn of(kind: &'static str) -> Self {
        Self {
            kind,
            ..Default::default()
        }
    }
    pub fn routine(&self) -> bool {
        ROUTINE.contains(&self.kind)
    }
}

impl Reminder {
    pub fn routine(&self) -> bool {
        self.items.iter().all(ReminderItem::routine)
    }

    /// The item that names the message: the first that is no mere reminder.
    pub fn first(&self) -> &ReminderItem {
        let important = self.items.iter().find(|item| !item.routine());
        important.unwrap_or(&self.items[0])
    }

    /// None when neither the fields of the Host nor the text say what it is.
    pub fn read(wake: &Value, text: &str) -> Option<Self> {
        let items: Vec<_> = wake["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|raw| {
                let kind = raw["kind"].as_str()?;
                let kind = *ROUTINE.iter().chain(&REPORTING).find(|k| **k == kind)?;
                Some(ReminderItem {
                    kind,
                    agent: word(raw["agent"].as_str()),
                    title: word(raw["title"].as_str()),
                    count: raw["count"].as_u64(),
                    remaining: word(raw["remaining"].as_str()),
                })
            })
            .collect();
        if !items.is_empty() {
            return Some(Self {
                items,
                at: word(wake["at"].as_str()),
            });
        }
        let items = from_text(text);
        (!items.is_empty()).then_some(Self { items, at: None })
    }
}

fn word(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The answer of a Bot that has nothing to tell. Same rule as the Host.
pub fn is_all_well(text: &str) -> bool {
    text.trim_matches(|c: char| !c.is_alphanumeric())
        .eq_ignore_ascii_case("ALERA_OK")
}

/// Whether `text` may still become that answer while it is written.
pub fn begins_all_well(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && "ALERA_OK".starts_with(text)
}

/// What workers and the user said is quoted and must name nothing.
fn own_lines(text: &str) -> Vec<&str> {
    let mut quoted = false;
    let mut lines = Vec::new();
    for line in text.lines() {
        if line.starts_with("<worker-report") {
            quoted = true;
        }
        if !quoted && !line.starts_with("> ") {
            lines.push(line.trim_end());
        }
        if line.contains("</worker-report>") {
            quoted = false;
        }
    }
    lines
}

fn status_kind(status: &str) -> Option<&'static str> {
    const STARTS: [(&str, &str); 21] = [
        ("working continuously for", "longRunning"),
        ("reported, and the user asks", "check"),
        ("reported ", "unaccepted"),
        ("reported", "report"),
        ("it asked the user", "needsYou"),
        ("waiting for an answer", "needsYou"),
        ("nothing heard since it started", "needsYou"),
        ("reset time arrived", "needsYou"),
        ("it answered your message", "reply"),
        ("the Bot never got it", "failed"),
        ("could not start", "failed"),
        ("unknown,", "uncertain"),
        ("its Terminal closed", "stopped"),
        ("stopped before", "stopped"),
        ("working, but silent", "stalled"),
        ("working, and not alone", "shared"),
        ("a queued message", "undelivered"),
        ("paused because", "quotaPaused"),
        ("the user typed", "typed"),
        ("the user answered", "terminalAnswer"),
        ("somebody typed", "unconfirmedInput"),
    ];
    let found = STARTS.iter().find(|(start, _)| status.starts_with(start));
    found.map(|(_, kind)| *kind)
}

fn from_text(text: &str) -> Vec<ReminderItem> {
    if text.starts_with("[Alera] Automatic check") {
        return vec![ReminderItem::of("autoCheck")];
    }
    if text.starts_with("[Alera] Something you left running") {
        return vec![ReminderItem::of("background")];
    }
    if !["Work update.", "Reminder.", "Quota alert."]
        .iter()
        .any(|head| {
            text.strip_prefix("[Alera] ")
                .is_some_and(|rest| rest.starts_with(head))
        })
    {
        return Vec::new();
    }
    let lines = own_lines(text);
    let mut items = Vec::new();
    let (mut title, mut kind, mut quota) = (None, None, None);
    let mut todos = None;
    let mut assignment = false;
    for (at, line) in lines.iter().enumerate() {
        if line.starts_with("Assignment: ") {
            (assignment, title, kind) = (true, None, None);
        } else if let Some(said) = line.strip_prefix("Title: ").filter(|_| assignment) {
            title = word(Some(said));
        } else if let Some(said) = line.strip_prefix("Status: ").filter(|_| assignment) {
            kind = status_kind(said);
        } else if let Some(agent) = line
            .strip_prefix("Agent: ")
            .or_else(|| line.strip_prefix("Bot: "))
            .filter(|_| assignment)
        {
            if let Some(kind) = kind {
                items.push(ReminderItem {
                    agent: word(Some(agent)),
                    title: title.clone(),
                    ..ReminderItem::of(kind)
                });
            }
            assignment = false;
        } else if let Some(agent) = line.strip_prefix("- Agent: ") {
            quota = Some(agent);
        } else if let Some((agent, left)) = quota.zip(line.strip_prefix("  Remaining: ")) {
            items.push(ReminderItem {
                agent: word(Some(agent)),
                remaining: word(left.split(' ').next()),
                ..ReminderItem::of("quota")
            });
            quota = None;
        } else if at > 0 && lines[at - 1].is_empty() {
            // A reminder has an empty line before it, the lines of its body do not.
            for (label, kind) in [
                ("Timer: ", "timer"),
                ("Todo: ", "todo"),
                ("Idle agents: ", "idle"),
                ("Work on another computer: ", "remoteWork"),
                ("Work from another computer: ", "peerWork"),
            ] {
                let Some(said) = line.strip_prefix(label) else {
                    continue;
                };
                if kind == "todo" {
                    todos = Some(items.len());
                }
                items.push(ReminderItem {
                    title: word(Some(said)),
                    ..ReminderItem::of(kind)
                });
            }
        }
    }
    if let Some(at) = todos {
        let numbered = |line: &&&str| {
            let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
            rest.len() < line.len() && rest.starts_with(". [")
        };
        let open = lines.iter().filter(numbered).count() as u64;
        items[at].count = (open > 0).then_some(open);
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fields_come_first_and_old_messages_are_read_from_their_lines() {
        let wake = json!({"items":[{"kind":"timer"},{"kind":"report","agent":"codex"}]});
        let read = Reminder::read(&wake, "").unwrap();
        assert_eq!((read.first().kind, read.routine()), ("report", false));
        let old = "[Alera] Work update.\n\nAssignment: a\nTitle: Editor\nStatus: reported\nAgent: Codex\n<worker-report>\nTitle: no\n</worker-report>\n";
        let read = Reminder::read(&Value::Null, old).unwrap();
        assert_eq!(read.items.len(), 1);
        assert_eq!(read.items[0].title.as_deref(), Some("Editor"));
        assert!(Reminder::read(&Value::Null, "Alera: something").is_none());
        assert!(is_all_well("**alera_ok**.") && !is_all_well("ALERA_OK, but red"));
    }
}
