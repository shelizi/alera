//! Says what a run of tool calls did in one sentence.
use super::{management_center::ManagementToolCall, *};

struct Wording {
    icon: UiIcon,
    done: [&'static str; 2],
    live: [&'static str; 2],
}

const KINDS: [Wording; 6] = [
    Wording {
        icon: UiIcon::File,
        done: ["Read {count} file", "Read {count} files"],
        live: ["Reading {count} file", "Reading {count} files"],
    },
    Wording {
        icon: UiIcon::Edit,
        done: ["Edited {count} file", "Edited {count} files"],
        live: ["Editing {count} file", "Editing {count} files"],
    },
    Wording {
        icon: UiIcon::Search,
        done: ["Searched {count} time", "Searched {count} times"],
        live: ["Searching {count} time", "Searching {count} times"],
    },
    Wording {
        icon: UiIcon::Terminal,
        done: ["Ran {count} command", "Ran {count} commands"],
        live: ["Running {count} command", "Running {count} commands"],
    },
    Wording {
        icon: UiIcon::Globe,
        done: ["Opened {count} web page", "Opened {count} web pages"],
        live: ["Opening {count} web page", "Opening {count} web pages"],
    },
    Wording {
        icon: UiIcon::Tool,
        done: ["Used {count} tool", "Used {count} tools"],
        live: ["Using {count} tool", "Using {count} tools"],
    },
];

fn kind_index(tool: &ManagementToolCall) -> usize {
    match tool.tool_kind.as_deref() {
        Some("read") => 0,
        Some("edit" | "delete" | "move") => 1,
        Some("search") => 2,
        Some("execute") => 3,
        Some("fetch") => 4,
        _ => 5,
    }
}

pub(super) fn tool_unfinished(tool: &ManagementToolCall) -> bool {
    matches!(tool.status(), Some("pending" | "in_progress"))
}

pub(super) fn failed_calls(calls: &[ManagementMessage]) -> usize {
    calls
        .iter()
        .filter_map(|call| call.tool.as_ref())
        .filter(|tool| tool.status() == Some("failed"))
        .count()
}

/// The one of its kind, or the general one for a mixed run.
pub(super) fn tool_icon(calls: &[ManagementMessage]) -> UiIcon {
    let mut kinds = calls
        .iter()
        .filter_map(|call| call.tool.as_ref())
        .map(kind_index);
    let first = kinds.next().unwrap_or(KINDS.len() - 1);
    if kinds.all(|kind| kind == first) {
        KINDS[first].icon
    } else {
        UiIcon::Tool
    }
}

/// Kinds follow their first appearance, so the sentence reads like the work
/// went. While `live`, unfinished calls are told in the present, at the end.
pub(super) fn tool_sentence(locale: UiLocale, calls: &[ManagementMessage], live: bool) -> String {
    let mut counts: Vec<(bool, usize, usize)> = Vec::new();
    for tool in calls.iter().filter_map(|call| call.tool.as_ref()) {
        let (kind, running) = (kind_index(tool), live && tool_unfinished(tool));
        match counts
            .iter_mut()
            .find(|entry| (entry.0, entry.1) == (running, kind))
        {
            Some(entry) => entry.2 += 1,
            None => counts.push((running, kind, 1)),
        }
    }
    counts.sort_by_key(|entry| entry.0);
    let mut clauses = counts
        .into_iter()
        .map(|(running, kind, count)| {
            let words = &KINDS[kind];
            let forms = if running { words.live } else { words.done };
            let source = forms[usize::from(count != 1)];
            chat_template(locale, source, "count", &count.to_string())
        })
        .collect::<Vec<_>>();
    if locale != UiLocale::English {
        return clauses.join("、");
    }
    for clause in clauses.iter_mut().skip(1) {
        clause[..1].make_ascii_lowercase();
    }
    match clauses.as_slice() {
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] if rest.len() > 1 => format!("{}, and {last}", rest.join(", ")),
        _ => clauses.concat(),
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_tool_sentences() {
    let tool = |kind: &str, status: &str| ManagementMessage {
        kind: "Tool",
        tool: Some(ManagementToolCall {
            statuses: vec![status.into()],
            tool_kind: Some(kind.into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let thought = ManagementMessage {
        kind: "Thought",
        ..Default::default()
    };
    let calls = [
        tool("read", "completed"),
        thought,
        tool("delete", "in_progress"),
        tool("read", "failed"),
        tool("execute", "completed"),
    ];
    let say = |live| tool_sentence(UiLocale::English, &calls, live);
    assert_eq!(say(true), "Read 2 files, ran 1 command, and editing 1 file");
    assert_eq!(say(false), "Read 2 files, edited 1 file, and ran 1 command");
    let say = |range: std::ops::Range<usize>| tool_sentence(UiLocale::English, &calls[range], true);
    assert_eq!(say(0..1), "Read 1 file");
    assert_eq!(say(2..3), "Editing 1 file");
    assert_eq!(say(3..5), "Read 1 file and ran 1 command");
    assert_eq!(
        tool_sentence(UiLocale::TraditionalChinese, &calls[3..], true),
        "讀取 1 個檔案、執行 1 個指令"
    );
    assert_eq!(failed_calls(&calls), 1);
    assert_eq!(tool_icon(&calls), UiIcon::Tool);
    assert_eq!(tool_icon(&calls[..2]), UiIcon::File);
}
