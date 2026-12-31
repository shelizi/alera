//! Puts the composer, the words around it and the OSC 7501 status together.
use super::blockers::{has_working_phrase, scan, scan_adjacent};
use super::codex::redraws_empty_composer;
use super::render::{incomplete_paint, parse, rows_plain};
use super::{claude, codex, composer};
use super::{AgentScreen, Question};

fn latest_osc_status(raw: &str) -> Option<Result<(&str, &str), ()>> {
    raw.rmatch_indices("\x1b]7501;").find_map(|(pos, marker)| {
        let data = &raw[pos + marker.len()..];
        match data.split_once(['\x07', '\x1b']) {
            Some(("?", _)) => None,
            Some(pair) => Some(Ok(pair)),
            None => Some(Err(())),
        }
    })
}

fn status_state(status: &str) -> Option<&str> {
    status
        .split([':', ';'])
        .find_map(|part| part.strip_prefix("state="))
}

/// The question that a status still stands for.
fn osc_question(agent: &str, status: &str, rest: &str, cols: u16, rows: u16) -> Option<Question> {
    if !matches!(status_state(status), Some("blocked" | "waiting")) {
        return None;
    }
    let redraw = rest.strip_prefix('\\').unwrap_or(rest);
    if agent != "codex"
        || !status.contains("startup/hooks")
        || !redraws_empty_composer(redraw, cols, rows)
    {
        Some(if status.contains("hook") {
            Question::HooksReview
        } else {
            Question::Confirm
        })
    } else {
        None
    }
}

// OSC status is not a screen cell. A startup block can outlive the dialog in
// the byte stream. Only a fresh, complete composer redraw after that status can
// retire it without an explicit ready event. Capability queries
// (`\x1b]7501;?`) are skipped so they neither falsely block nor mask an earlier
// real status update. An error means that the status cannot be trusted.
fn standing_question(
    agent: &str,
    raw: &str,
    (cols, rows): (u16, u16),
    allow_osc_error: bool,
) -> Result<Option<Question>, ()> {
    let Some(latest) = latest_osc_status(raw) else {
        return Ok(None);
    };
    let (status, rest) = latest?;
    match status_state(status) {
        Some("blocked" | "waiting") => Ok(osc_question(agent, status, rest, cols, rows)),
        Some("ready" | "idle") => Ok(None),
        Some("error") if allow_osc_error => Ok(None),
        _ => Err(()),
    }
}

/// The program turned bracketed paste or its own screen off.
fn left_the_terminal(agent: &str, raw: &str) -> bool {
    raw.rsplit_once("\x1b[?2004l")
        .is_some_and(|(_, tail)| !tail.contains("\x1b[?2004h"))
        // agy leaves alt-screen (`?1049l`) to draw its main idle composer on
        // the normal buffer while keeping bracketed paste (`?2004h`) enabled.
        || (agent != "agy"
            && raw
                .rsplit_once("\x1b[?1049l")
                .is_some_and(|(_, tail)| !tail.contains("\x1b[?1049h")))
}

/// What speaks against typing when no empty input has to be seen. None says
/// only that nothing was found, not that the input is empty.
pub(in crate::terminal_host::server) fn blocker(
    agent: &str,
    raw: &str,
    dims: (u16, u16),
) -> Option<AgentScreen> {
    let (cols, rows) = dims;
    let Some(terminal) = parse(raw.as_bytes(), dims) else {
        return Some(AgentScreen::Unknown);
    };
    let Ok(question) = standing_question(agent, raw, dims, false) else {
        return Some(AgentScreen::Unknown);
    };
    let full_plain = rows_plain(terminal.screen(), cols, 0, rows, None);
    scan(agent, &full_plain, agent == "agy")
        .or(question.map(AgentScreen::Asking))
        .or_else(|| left_the_terminal(agent, raw).then_some(AgentScreen::Unknown))
}

/// `EmptyComposer` is the only answer that allows typing. Text in the input is
/// not looked for here and reads as `Unknown`. With `allow_osc_error`, an Agent
/// that stopped on its own with `state=error` can still be idle.
pub(in crate::terminal_host::server) fn idle_prompt(
    agent: &str,
    raw: &str,
    dims: (u16, u16),
    allow_osc_error: bool,
) -> AgentScreen {
    let (cols, rows) = dims;
    let Some(terminal) = parse(raw.as_bytes(), dims) else {
        return AgentScreen::Unknown;
    };
    let screen = terminal.screen();
    let Ok(question) = standing_question(agent, raw, dims, allow_osc_error) else {
        return AgentScreen::Unknown;
    };

    let Some(found) = composer::find(agent, screen, cols, false) else {
        let full_plain = rows_plain(screen, cols, 0, rows, None);
        return scan(agent, &full_plain, agent == "agy")
            .or(question.map(AgentScreen::Asking))
            .unwrap_or(AgentScreen::Unknown);
    };
    let adjacent_plain = rows_plain(screen, cols, found.guard_top, found.top, None);
    let composer_and_below = rows_plain(screen, cols, found.top, rows, None);
    if let Some(blocked) = scan(agent, &composer_and_below, found.allow_agy_auto_approved)
        .or_else(|| scan_adjacent(&adjacent_plain))
        .or(question.map(AgentScreen::Asking))
    {
        return blocked;
    }
    if left_the_terminal(agent, raw) || screen.hide_cursor() || incomplete_paint(raw) {
        return AgentScreen::Unknown;
    }
    if has_working_phrase(&composer_and_below) {
        return AgentScreen::Working;
    }
    // Claude rotates dimmed placeholder prompts that can end with `?`
    // (for example: Try "how do I log an error?"). Ignore `?` only inside
    // the verified dimmed composer row, never anywhere else in the
    // composer-and-below region.
    let question_text = if agent == "claude" {
        rows_plain(screen, cols, found.top, rows, Some(found.prompt_row))
    } else {
        composer_and_below
    };
    if question_text.replace("? for shortcuts", "").contains('?') {
        return AgentScreen::Unknown;
    }
    AgentScreen::EmptyComposer
}

/// The screen of an Agent that was stopped. Unlike `idle_prompt` it looks for
/// text in the input. `Unknown` means here that no input was recognized and
/// nothing else was found. None when the screen cannot be drawn.
pub(in crate::terminal_host::server) fn stopped_worker(
    agent: &str,
    raw: &str,
    dims: (u16, u16),
) -> Option<AgentScreen> {
    let (cols, rows) = dims;
    let terminal = parse(raw.as_bytes(), dims)?;
    let screen = terminal.screen();
    let question = latest_osc_status(raw)
        .and_then(Result::ok)
        .and_then(|(status, rest)| osc_question(agent, status, rest, cols, rows))
        .map(AgentScreen::Asking);

    let Some(found) = composer::find(agent, screen, cols, true) else {
        let full_plain = rows_plain(screen, cols, 0, rows, None);
        return Some(
            scan(agent, &full_plain, agent == "agy")
                .or(question)
                .unwrap_or(AgentScreen::Unknown),
        );
    };
    let adjacent_plain = rows_plain(screen, cols, found.guard_top, found.top, None);
    let composer_and_below = rows_plain(screen, cols, found.top, rows, None);
    let adjacent = scan_adjacent(&adjacent_plain);
    let working = adjacent == Some(AgentScreen::Working);
    Some(
        scan(agent, &composer_and_below, found.allow_agy_auto_approved)
            .or(adjacent.filter(|_| !working))
            .or(question)
            .unwrap_or(match (found.has_draft, working) {
                (true, _) => AgentScreen::UserText,
                (false, true) => AgentScreen::Working,
                (false, false) => AgentScreen::EmptyComposer,
            }),
    )
}

/// Whether an Agent is in the middle of a turn, from the row it draws itself.
/// `Unknown` also stands for every Agent whose status row is not known. Only
/// the place where the program draws the words counts, because an Agent can
/// also write them in an answer.
pub(in crate::terminal_host::server) fn work(
    agent: &str,
    raw: &[u8],
    dims: (u16, u16),
) -> AgentScreen {
    let works = match agent {
        "claude" => claude::works,
        "codex" => codex::works,
        _ => return AgentScreen::Unknown,
    };
    if incomplete_paint(&String::from_utf8_lossy(raw)) {
        return AgentScreen::Unknown;
    }
    let Some(terminal) = parse(raw, dims) else {
        return AgentScreen::Unknown;
    };
    let lines: Vec<String> = terminal
        .screen()
        .rows(0, dims.0)
        .map(|line| line.trim_end().to_owned())
        .collect();
    if works(&lines) {
        AgentScreen::Working
    } else {
        AgentScreen::Unknown
    }
}
