//! Which transcript rows exist. Pure, so folding can be tested without a window.
use super::*;

/// Bounds one run, so a long history never builds every call in one element.
const MAX_TOOL_RUN: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowKind {
    Message,
    Tools,
    /// What the Agent considered, as one quiet line.
    Thought,
    /// The work of a finished turn, behind one line.
    Turn {
        elapsed_ms: Option<u64>,
        open: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TranscriptRow {
    pub kind: RowKind,
    pub range: std::ops::Range<usize>,
    /// Follows event identity, so a row keeps its state while pages shift it.
    pub key: String,
}

/// Why a turn ended, on the message that ends it.
pub(super) fn turn_end(message: &ManagementMessage) -> Option<&str> {
    if message.kind != "Status" {
        return None;
    }
    match message.text.as_str() {
        "Prompt rejected" => Some("rejected"),
        text if text.starts_with("Turn interrupted;") => Some("interrupted"),
        text => text.strip_prefix("Turn: "),
    }
}

fn generation(message: &ManagementMessage) -> Option<&str> {
    let (generation, _) = message.tool.as_ref()?.key.split_once(':')?;
    (!generation.is_empty()).then_some(generation)
}

struct Rows<'a> {
    messages: &'a [ManagementMessage],
    rows: Vec<TranscriptRow>,
}

impl Rows<'_> {
    fn push(&mut self, kind: RowKind, range: std::ops::Range<usize>, key: String) {
        self.rows.push(TranscriptRow { kind, range, key });
    }

    fn work(&mut self, mut start: usize, end: usize) {
        while start < end {
            let first = &self.messages[start];
            let mut next = start + 1;
            let run = generation(first);
            while run.is_some()
                && next < end
                && next - start < MAX_TOOL_RUN
                && generation(&self.messages[next]) == run
            {
                next += 1;
            }
            while first.kind == "Thought" && next < end && self.messages[next].kind == "Thought" {
                next += 1;
            }
            let kind = if first.tool.is_some() {
                RowKind::Tools
            } else if first.kind == "Thought" {
                RowKind::Thought
            } else {
                RowKind::Message
            };
            self.push(kind, start..next, format!("message:{}", first.key));
            start = next;
        }
    }

    fn turn(&mut self, start: usize, finish: usize, is_open: &dyn Fn(&str) -> bool) {
        let end = &self.messages[finish];
        if turn_end(end) != Some("end_turn") {
            return self.work(start, finish + 1);
        }
        // Host notes may follow the answer; they do not make it part of the work.
        let mut tail = finish;
        while tail > start && matches!(self.messages[tail - 1].kind, "Status" | "Thought") {
            tail -= 1;
        }
        let mut answer = tail;
        while answer > start && self.messages[answer - 1].kind == "Agent" {
            answer -= 1;
        }
        if answer == tail {
            // Nothing answers, so nothing is hidden.
            self.work(start, finish);
            answer = finish;
        }
        let hidden = if answer < finish {
            start..answer
        } else {
            answer..answer
        };
        if !hidden.is_empty() || end.elapsed_ms.is_some() {
            let key = format!("turn:{}", end.key);
            let open = !hidden.is_empty() && is_open(&key);
            let kind = RowKind::Turn {
                elapsed_ms: end.elapsed_ms,
                open,
            };
            self.push(kind, hidden.clone(), key);
            if open {
                self.work(hidden.start, hidden.end);
            }
        }
        self.work(answer, finish);
    }
}

/// Consecutive tool calls share a row. The work before the answer of a turn
/// that ended normally folds; a failed, cancelled or running turn never does.
pub(super) fn transcript_rows(
    messages: &[ManagementMessage],
    is_open: &dyn Fn(&str) -> bool,
) -> Vec<TranscriptRow> {
    let mut rows = Rows {
        messages,
        rows: Vec::with_capacity(messages.len()),
    };
    let mut start = 0;
    for (index, message) in messages.iter().enumerate() {
        if message.kind == "You" {
            rows.work(start, index);
            rows.work(index, index + 1);
            start = index + 1;
        } else if turn_end(message).is_some() {
            rows.turn(start, index, is_open);
            start = index + 1;
        }
    }
    rows.work(start, messages.len());
    rows.rows
}

pub(super) fn duration_text(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m {:02}s", seconds / 60, seconds % 60),
        _ => format!("{}h {:02}m", seconds / 3600, seconds / 60 % 60),
    }
}

/// Order of first appearance, so the sentence reads like the work went.
const KINDS: [(&str, &str, &str, &str); 6] = [
    (
        "read",
        "Read {count} file",
        "Read {count} files",
        "Reading…",
    ),
    (
        "edit",
        "Changed {count} file",
        "Changed {count} files",
        "Changing files…",
    ),
    (
        "search",
        "Searched {count} time",
        "Searched {count} times",
        "Searching…",
    ),
    (
        "execute",
        "Ran {count} command",
        "Ran {count} commands",
        "Running a command…",
    ),
    (
        "fetch",
        "Opened {count} web page",
        "Opened {count} web pages",
        "Opening a web page…",
    ),
    (
        "other",
        "Used {count} tool",
        "Used {count} tools",
        "Using a tool…",
    ),
];

fn kind_index(tool: &management_center::ManagementToolCall) -> usize {
    match tool.tool_kind.as_deref() {
        Some("read") => 0,
        Some("edit" | "delete" | "move") => 1,
        Some("search") => 2,
        Some("execute") => 3,
        Some("fetch") => 4,
        _ => 5,
    }
}

pub(super) fn tool_unfinished(tool: &management_center::ManagementToolCall) -> bool {
    matches!(tool.status(), Some("pending" | "in_progress"))
}

pub(super) fn failed_calls(calls: &[ManagementMessage]) -> usize {
    calls
        .iter()
        .filter_map(|call| call.tool.as_ref())
        .filter(|tool| tool.status() == Some("failed"))
        .count()
}

/// Says what a run of calls did. While `live`, unfinished calls are told in the
/// present and are not counted as done.
pub(super) fn tool_sentence(locale: UiLocale, calls: &[ManagementMessage], live: bool) -> String {
    let mut counts: Vec<(usize, usize)> = Vec::new();
    let mut running = None;
    for tool in calls.iter().filter_map(|call| call.tool.as_ref()) {
        let kind = kind_index(tool);
        if live && tool_unfinished(tool) {
            running = Some(kind);
        } else if let Some(entry) = counts.iter_mut().find(|(known, _)| *known == kind) {
            entry.1 += 1;
        } else {
            counts.push((kind, 1));
        }
    }
    let mut clauses = counts
        .into_iter()
        .map(|(kind, count)| {
            let source = if count == 1 {
                KINDS[kind].1
            } else {
                KINDS[kind].2
            };
            chat_template(locale, source, "count", &count.to_string())
        })
        .collect::<Vec<_>>();
    clauses.extend(running.map(|kind| chat_text(locale, KINDS[kind].3)));
    if locale != UiLocale::English {
        return clauses.join("、");
    }
    for clause in clauses.iter_mut().skip(1) {
        clause[..1].make_ascii_lowercase();
    }
    clauses.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(key: &str, kind: &'static str, text: &str) -> ManagementMessage {
        ManagementMessage {
            key: format!("g:{key}"),
            kind,
            text: text.into(),
            tool: None,
            ..Default::default()
        }
    }
    fn tool(key: &str, kind: &str, status: &str) -> ManagementMessage {
        let mut row = message(key, "Tool", key);
        row.tool = Some(management_center::ManagementToolCall {
            key: row.key.clone(),
            id: None,
            statuses: vec![status.into()],
            updates: 1,
            tool_kind: Some(kind.into()),
            result_summary: None,
            ..Default::default()
        });
        row
    }
    fn end(key: &str, reason: &str, elapsed_ms: Option<u64>) -> ManagementMessage {
        let mut row = message(key, "Status", &format!("Turn: {reason}"));
        row.elapsed_ms = elapsed_ms;
        row
    }
    fn shape(rows: &[TranscriptRow]) -> Vec<(RowKind, std::ops::Range<usize>)> {
        rows.iter()
            .map(|row| (row.kind, row.range.clone()))
            .collect()
    }
    const M: RowKind = RowKind::Message;
    const T: RowKind = RowKind::Tools;

    #[test]
    fn management_bot_chat_folds_only_finished_answered_turns() {
        let mut messages = vec![
            message("1", "You", "fix it"),
            message("2", "Agent", "Looking."),
            tool("3", "read", "completed"),
            tool("4", "read", "failed"),
            message("5", "Agent", "Done."),
            message("6", "Status", "Management action: applied"),
        ];
        // Still running: everything is visible.
        assert_eq!(
            shape(&transcript_rows(&messages, &|_| false)),
            [(M, 0..1), (M, 1..2), (T, 2..4), (M, 4..5), (M, 5..6)]
        );
        messages.push(end("7", "end_turn", Some(32_000)));
        let fold = |open| RowKind::Turn {
            elapsed_ms: Some(32_000),
            open,
        };
        let rows = transcript_rows(&messages, &|_| false);
        assert_eq!(
            shape(&rows),
            [(M, 0..1), (fold(false), 1..4), (M, 4..5), (M, 5..6)]
        );
        assert_eq!(rows[1].key, "turn:g:7");
        assert_eq!(
            shape(&transcript_rows(&messages, &|key| key == "turn:g:7")),
            [
                (M, 0..1),
                (fold(true), 1..4),
                (M, 1..2),
                (T, 2..4),
                (M, 4..5),
                (M, 5..6)
            ]
        );
        for reason in ["cancelled", "refusal", "max_tokens"] {
            messages[6] = end("7", reason, Some(1));
            let rows = transcript_rows(&messages, &|_| false);
            assert_eq!(rows.last().unwrap().range, 6..7, "{reason} stays visible");
            assert_eq!(rows.len(), 6, "{reason} hides nothing");
        }
    }

    #[test]
    fn management_bot_chat_groups_thoughts_and_folds_them_with_the_work() {
        let mut messages = vec![
            message("1", "You", "go"),
            message("2", "Thought", "a"),
            message("3", "Thought", "b"),
            tool("4", "read", "completed"),
            message("5", "Thought", "c"),
        ];
        const H: RowKind = RowKind::Thought;
        let rows = transcript_rows(&messages, &|_| false);
        assert_eq!(shape(&rows), [(M, 0..1), (H, 1..3), (T, 3..4), (H, 4..5)]);
        assert_eq!(rows[1].key, "message:g:2");
        messages.push(message("6", "Agent", "Done."));
        messages.push(message("7", "Thought", "d"));
        messages.push(end("8", "end_turn", None));
        let fold = RowKind::Turn {
            elapsed_ms: None,
            open: false,
        };
        assert_eq!(
            shape(&transcript_rows(&messages, &|_| false)),
            [(M, 0..1), (fold, 1..5), (M, 5..6), (H, 6..7)]
        );
    }

    #[test]
    fn management_bot_chat_never_hides_a_turn_without_an_answer() {
        let messages = [
            message("1", "You", "go"),
            tool("2", "execute", "completed"),
            end("3", "end_turn", None),
            message("4", "You", "again"),
            message("5", "Agent", "Hi."),
            end("6", "end_turn", None),
        ];
        assert_eq!(
            shape(&transcript_rows(&messages, &|_| true)),
            [(M, 0..1), (T, 1..2), (M, 3..4), (M, 4..5)]
        );
        assert!(transcript_rows(&[], &|_| false).is_empty());
    }

    #[test]
    fn management_bot_chat_tool_runs_are_bounded_and_keep_generations_apart() {
        let mut messages = (0..30)
            .map(|i| tool(&i.to_string(), "read", "completed"))
            .collect::<Vec<_>>();
        messages.push(tool("x", "read", "completed"));
        messages[30].tool.as_mut().unwrap().key = "other:1".into();
        let lengths = transcript_rows(&messages, &|_| false)
            .iter()
            .map(|row| row.range.len())
            .collect::<Vec<_>>();
        assert_eq!(lengths, [24, 6, 1]);
    }

    #[test]
    fn management_bot_chat_tool_sentences() {
        let calls = [
            tool("1", "read", "completed"),
            tool("2", "read", "failed"),
            tool("3", "execute", "completed"),
            tool("4", "delete", "in_progress"),
        ];
        let say = |live| tool_sentence(UiLocale::English, &calls, live);
        assert_eq!(say(true), "Read 2 files, ran 1 command, changing files…");
        assert_eq!(say(false), "Read 2 files, ran 1 command, changed 1 file");
        assert_eq!(
            tool_sentence(UiLocale::TraditionalChinese, &calls[..3], true),
            "讀取 2 個檔案、執行 1 個指令"
        );
        assert_eq!(failed_calls(&calls), 1);
    }

    #[test]
    fn management_bot_chat_durations() {
        assert_eq!(duration_text(900), "0s");
        assert_eq!(duration_text(32_400), "32s");
        assert_eq!(duration_text(125_000), "2m 05s");
        assert_eq!(duration_text(3_900_000), "1h 05m");
    }
}
