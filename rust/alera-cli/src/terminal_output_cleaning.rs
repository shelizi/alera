//! Makes terminal output short enough for a Bot to read often: no control
//! codes, no redraws of the same line, and no middle part of long output.
//! Errors, results, questions and limits always stay. It runs in the MCP
//! process, so a large page never blocks the Host.
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::LazyLock;

/// Shorter output is never cut.
const LONG: usize = 4096;
const HEAD: usize = 800;
const TAIL: usize = 1800;
/// A failure is explained, and a question answered, in the lines below it.
const LINES_BEFORE: usize = 1;
const LINES_AFTER: usize = 5;
const LONG_LINE: usize = 1000;
const LINE_HEAD: usize = 600;
const LINE_TAIL: usize = 200;
/// For a reader that does not know the size. Lines below the real last row
/// are only lost when they are drawn over.
const UNKNOWN_SIZE: (u16, u16) = (200, 100);
const MAX_CELLS: usize = 128 * 1024;

const SPINNERS: &str = "✳✢✶✻✽◐◓◑◒◴◷◶◵⣾⣽⣻⢿⡿⣟⣯⣷";
const BARS: &str = "█▓▒░▏▎▍▌▋▊▉━╸╺";

/// Too many of these only cost tokens. One too few hides something.
const IMPORTANT: &[&str] = &[
    "error",
    "fail",
    "panic",
    "exception",
    "traceback",
    "fatal",
    "denied",
    "refused",
    "reject",
    "cannot",
    "can't",
    "could not",
    "couldn't",
    "unable",
    "timed out",
    "timeout",
    "conflict",
    "abort",
    "killed",
    "crash",
    "assert",
    "not found",
    "no such",
    "missing",
    "invalid",
    "unexpected",
    "undefined",
    "unresolved",
    "test result",
    "exit code",
    "exited with",
    "exit status",
    "quota",
    "limit",
    "credit",
    "429",
    "too many requests",
    "throttl",
    "overloaded",
    "resets ",
    "upgrade",
    "billing",
    "payment",
    "confirm",
    "permission",
    "permit",
    "approv",
    "allow",
    "trust",
    "sign in",
    "sign-in",
    "log in",
    "login",
    "authenticat",
    "authoriz",
    "oauth",
    "api key",
    "password",
    "passphrase",
    "press enter",
    "yes/no",
    "y/n",
    "accept",
    "continue?",
    "select an option",
    "proceed",
    "do you ",
    "would you ",
    "hooks need review",
    "hooks are new",
    "review hooks",
    "waiting for",
    "錯誤",
    "失敗",
    "例外",
    "無法",
    "拒絕",
    "逾時",
    "衝突",
    "找不到",
    "確認",
    "允許",
    "同意",
    "是否",
    "額度",
    "上限",
    "用完",
    "登入",
    "密碼",
    "错误",
    "失败",
    "无法",
    "拒绝",
    "超时",
    "冲突",
    "确认",
    "允许",
    "额度",
    "限额",
    "登录",
    "密码",
];

static COUNTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b\d+\s+(?:tests?\s+)?(?:passed|passing|failed|failing|skipped|ignored)\b|\d+ (?:通過|通过)")
        .unwrap()
});
static PASSED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\s*(?:test .+ \.\.\. ok|[✓✔] .*|ok \d+ .*|PASS .*|.*\bPASSED(?:\s+\[\s*\d+%\])?)$",
    )
    .unwrap()
});
static PERCENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(?:\.\d+)?\s?%").unwrap());
static TIMES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b\d{1,2}:\d{2}(?::\d{2})?\b|\b(?:\d+h\s*)?(?:\d+m\s*)?\d+(?:\.\d+)?m?s\b|\b\d+m\b",
    )
    .unwrap()
});
static NUMBERS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\d+(?:[.,]\d+)*\s?(?:[kKMG]i?B?)?").unwrap());
/// What is left of a sequence that began on the page before.
static CUT_SEQUENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\[[\d;?]+[A-Za-z]|\d*(?:;\d+)+[A-Za-z]|\d+;[^\x1b\n]{0,200}\x07)").unwrap()
});

pub(crate) fn is_important(line: &str) -> bool {
    if COUNTED.is_match(line) {
        return true;
    }
    if PASSED.is_match(line) {
        return false;
    }
    let lower = line.to_lowercase();
    IMPORTANT.iter().any(|word| lower.contains(word))
        || line.trim_end().ends_with(['?', '？'])
        || line.contains(['✗', '✘', '✖', '❌', '⨯', '⚠', '❯'])
}

fn is_spinner(ch: char) -> bool {
    ('\u{2800}'..='\u{28FF}').contains(&ch) || SPINNERS.contains(ch)
}

/// A line a program keeps changing in place, such as a progress bar.
fn is_progress(line: &str) -> bool {
    line.chars().any(|ch| is_spinner(ch) || BARS.contains(ch))
        || PERCENT.is_match(line)
        || line.contains("esc to interrupt")
}

/// Equal for two states of the same progress line. Of an important line only
/// time and percent may differ, because another number is another message.
fn progress_key(line: &str) -> String {
    let still: String = line
        .chars()
        .filter(|ch| !is_spinner(*ch) && !BARS.contains(*ch))
        .collect();
    let still = PERCENT.replace_all(&still, "");
    let mut still = TIMES.replace_all(&still, "").into_owned();
    if !is_important(line) {
        still = NUMBERS.replace_all(&still, "").into_owned();
    }
    let words = still.split_whitespace().collect::<Vec<_>>().join(" ");
    words.trim_end_matches(['.', '…', ' ']).to_owned()
}

fn same_progress(one: &str, other: &str) -> bool {
    is_progress(one) && is_progress(other) && progress_key(one) == progress_key(other)
}

/// Rules and empty borders.
fn is_decoration(line: &str) -> bool {
    let mut drawn = 0;
    for ch in line.chars().filter(|ch| !ch.is_whitespace()) {
        if !('\u{2500}'..='\u{259F}').contains(&ch) && !matches!(ch, '-' | '=' | '_' | '|') {
            return false;
        }
        drawn += 1;
    }
    drawn >= 3
}

enum Part<'a> {
    Char(char),
    /// Parameters and final letter.
    Csi(&'a str, char),
    Osc(&'a str),
    Other,
}

/// The first part of `text` and how many bytes it takes.
fn next_part(text: &str) -> Option<(Part<'_>, usize)> {
    let first = text.chars().next()?;
    if first != '\x1b' {
        return Some((Part::Char(first), first.len_utf8()));
    }
    let Some(kind) = text[1..].chars().next() else {
        return Some((Part::Other, 1));
    };
    let body = 1 + kind.len_utf8();
    match kind {
        '[' => {
            for (at, ch) in text[body..].char_indices() {
                if ('@'..='~').contains(&ch) {
                    return Some((Part::Csi(&text[body..body + at], ch), body + at + 1));
                }
                // Broken off. What follows is text again.
                if !(' '..='?').contains(&ch) {
                    return Some((Part::Other, body + at));
                }
            }
            Some((Part::Other, text.len()))
        }
        ']' | 'P' | '_' | '^' | 'X' => {
            let rest = &text[body..];
            // Never let a sequence without an end hide the lines after it.
            let end = rest.find(['\x07', '\x1b', '\n']).unwrap_or(rest.len());
            let closing = match &rest[end..] {
                after if after.starts_with('\x07') => 1,
                after if after.starts_with("\x1b\\") => 2,
                _ => 0,
            };
            let part = match kind {
                ']' => Part::Osc(&rest[..end]),
                _ => Part::Other,
            };
            Some((part, body + end + closing))
        }
        '(' | ')' | '*' | '+' | '#' | '%' => {
            let set = text[body..].chars().next().map_or(0, char::len_utf8);
            Some((Part::Other, body + set))
        }
        '\x1b' => Some((Part::Other, 1)),
        _ => Some((Part::Other, body)),
    }
}

/// What a program tells the terminal and not the reader. The status Agents
/// report this way can be the only place that names a limit.
fn told_by_sequence(told: &str) -> Option<String> {
    if let Some(status) = told.strip_prefix("7501;") {
        return Some(format!("[Agent status] {status}"));
    }
    let notice = told
        .strip_prefix("9;")
        .filter(|text| !text.starts_with("4;"))
        .or_else(|| told.strip_prefix("777;notify;"))?;
    is_important(notice).then(|| format!("[Notification] {notice}"))
}

fn draws_anywhere(text: &str) -> bool {
    let mut rest = text;
    while let Some((part, size)) = next_part(rest) {
        if let Part::Csi(given, last) = part {
            if matches!(
                last,
                'H' | 'f' | 'A' | 'B' | 'd' | 'E' | 'F' | 'J' | 'L' | 'M' | 'S' | 'T'
            ) || (last == 'h' && given.contains("1049"))
            {
                return true;
            }
        }
        rest = &rest[size..];
    }
    false
}

fn number(given: &str, missing: usize) -> usize {
    let first = given.split(';').next().unwrap_or_default();
    first.parse().unwrap_or(missing).min(LONG)
}

/// Output of a program that only writes on, or over the present line.
fn written_lines(text: &str) -> Vec<String> {
    fn end(lines: &mut Vec<String>, line: &[char], kept: &mut bool) {
        let line: String = line.iter().collect();
        let line = line.trim_end();
        if !(*kept && lines.last().is_some_and(|last| last == line)) {
            lines.push(line.to_owned());
        }
        *kept = false;
    }
    let mut lines = Vec::new();
    let mut line: Vec<char> = Vec::new();
    let mut at = 0;
    // Whether the last of `lines` is the state of `line` before a change.
    let mut kept = false;
    let mut rest = text;
    while let Some((part, size)) = next_part(rest) {
        rest = &rest[size..];
        let wipes = match part {
            Part::Char('\r') => !rest.trim_start_matches('\r').starts_with('\n'),
            Part::Csi(given, 'K') => at < line.len() || number(given, 0) > 0,
            _ => false,
        };
        if wipes {
            let state: String = line.iter().collect();
            let state = state.trim_end();
            if is_important(state) && lines.last().is_none_or(|last| last != state) {
                lines.push(state.to_owned());
                kept = true;
            }
        }
        match part {
            Part::Char('\n') => {
                end(&mut lines, &line, &mut kept);
                line.clear();
                at = 0;
            }
            Part::Char('\r') => at = 0,
            Part::Char('\x08') => at = at.saturating_sub(1),
            Part::Char(ch) if ch.is_control() && ch != '\t' => {}
            Part::Char(ch) => {
                if line.len() <= at {
                    line.resize(at + 1, ' ');
                }
                line[at] = ch;
                at += 1;
            }
            Part::Csi(given, 'K') => match number(given, 0) {
                0 => line.truncate(at),
                1 => line.iter_mut().take(at + 1).for_each(|ch| *ch = ' '),
                _ => line.clear(),
            },
            Part::Csi(given, 'G') => at = number(given, 1).saturating_sub(1),
            Part::Csi(given, 'C') => at = (at + number(given, 1).max(1)).min(MAX_CELLS),
            Part::Csi(given, 'D') => at = at.saturating_sub(number(given, 1).max(1)),
            Part::Csi(given, 'X') => {
                let count = number(given, 1).max(1);
                line.iter_mut()
                    .skip(at)
                    .take(count)
                    .for_each(|ch| *ch = ' ');
            }
            Part::Csi(..) | Part::Osc(_) | Part::Other => {}
        }
    }
    if !line.is_empty() {
        end(&mut lines, &line, &mut kept);
    }
    lines
}

/// The rows of a screen, with wrapped ones joined again.
fn rows_of(screen: &vt100::Screen) -> Vec<String> {
    let (_, cols) = screen.size();
    let mut lines: Vec<String> = Vec::new();
    let mut goes_on = false;
    for (index, row) in screen.rows(0, cols).enumerate() {
        match lines.last_mut().filter(|_| goes_on) {
            Some(line) => line.push_str(&row),
            None => lines.push(row),
        }
        goes_on = screen.row_wrapped(index as u16);
    }
    for line in &mut lines {
        line.truncate(line.trim_end().len());
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// Output of a program that draws a whole screen: first what is no longer
/// shown, each line once, then the screen as it is at the end.
fn drawn_lines(text: &str, size: Option<(u16, u16)>) -> Vec<String> {
    let (cols, rows) = size
        .filter(|(cols, rows)| {
            *cols > 0 && *rows > 0 && usize::from(*cols) * usize::from(*rows) <= MAX_CELLS
        })
        .unwrap_or(UNKNOWN_SIZE);
    let mut terminal = vt100::Parser::new(rows, cols, 0);
    let mut shown: Vec<String> = Vec::new();
    let mut gone: Vec<String> = Vec::new();
    let mut look = |screen: &vt100::Screen, shown: &mut Vec<String>| {
        let now = rows_of(screen);
        for old in shown.iter().filter(|old| !old.is_empty()) {
            // A line that is still being written begins with the old one.
            let stays = now
                .iter()
                .any(|line| line.starts_with(old.as_str()) || same_progress(line, old));
            if !stays && (is_important(old) || !is_progress(old)) {
                gone.push(old.clone());
            }
        }
        *shown = now;
    };
    let mut written = 0;
    let mut rest = text;
    while let Some((part, size)) = next_part(rest) {
        let changes = match part {
            Part::Char('\n') => terminal.screen().cursor_position().0 + 1 >= rows,
            Part::Char('\r') => !rest[size..].trim_start_matches('\r').starts_with('\n'),
            Part::Csi(_, last) => !matches!(last, 'm' | 'C' | 'D' | 'n' | 'q' | 't' | 'c'),
            _ => false,
        };
        if written > 0 && (changes || written >= usize::from(cols)) {
            look(terminal.screen(), &mut shown);
            written = 0;
        }
        if matches!(part, Part::Char(ch) if !ch.is_control()) {
            written += 1;
        }
        terminal.process(&rest.as_bytes()[..size]);
        rest = &rest[size..];
    }
    look(terminal.screen(), &mut shown);
    // The last time a line was seen tells best where it belongs.
    let mut seen: HashSet<&str> = shown.iter().map(String::as_str).collect();
    let mut history: Vec<String> = Vec::new();
    for line in gone.iter().rev() {
        let mut later = history.iter().chain(&shown);
        let part_of_another = later.any(|later| later.starts_with(line.as_str()));
        if seen.insert(line) && !part_of_another {
            history.push(line.clone());
        }
    }
    drop(seen);
    history.reverse();
    history.extend(shown);
    history
}

pub(crate) struct Cleaned {
    pub(crate) text: String,
    /// Lines of the middle that are not in the text.
    pub(crate) left_out: usize,
    /// Repeated lines, earlier states of a progress line, and rules.
    pub(crate) merged: usize,
}

fn shortened(line: String) -> String {
    let count = line.chars().count();
    if count <= LONG_LINE || is_important(&line) {
        return line;
    }
    let head: String = line.chars().take(LINE_HEAD).collect();
    let tail: String = line.chars().skip(count - LINE_TAIL).collect();
    let cut = count - LINE_HEAD - LINE_TAIL;
    format!("{head}[... {cut} characters left out ...]{tail}")
}

/// Which lines of long output to show.
fn worth_showing(lines: &[String]) -> Vec<bool> {
    let mut keep = vec![false; lines.len()];
    let mut size = 0;
    for (line, keep) in lines.iter().zip(&mut keep) {
        size += line.len() + 1;
        if size > HEAD {
            break;
        }
        *keep = true;
    }
    size = 0;
    for (line, keep) in lines.iter().zip(&mut keep).rev() {
        size += line.len() + 1;
        // The last line is what the program says now.
        *keep = true;
        if size > TAIL {
            break;
        }
    }
    for (index, _) in lines
        .iter()
        .enumerate()
        .filter(|(_, line)| is_important(line))
    {
        let end = (index + LINES_AFTER + 1).min(lines.len());
        keep[index.saturating_sub(LINES_BEFORE)..end].fill(true);
    }
    keep
}

pub(crate) fn clean(raw: &str, size: Option<(u16, u16)>) -> Cleaned {
    let text = match CUT_SEQUENCE.find(raw) {
        Some(cut) => &raw[cut.end()..],
        None => raw,
    };
    let mut found = match draws_anywhere(text) {
        true => drawn_lines(text, size),
        false => written_lines(text),
    };
    let mut told = Vec::new();
    let mut rest = text;
    while let Some((part, size)) = next_part(rest) {
        if let Part::Osc(sequence) = part {
            told.extend(told_by_sequence(sequence));
        }
        rest = &rest[size..];
    }
    // Only the present status counts, but every other notice.
    let status = told
        .iter()
        .rposition(|line| line.starts_with("[Agent status]"));
    let told = told.into_iter().enumerate();
    let told = told.filter(|(at, line)| Some(*at) == status || !line.starts_with("[Agent status]"));
    found.extend(told.map(|(_, line)| line));

    let mut merged = 0;
    let mut lines: Vec<(String, usize)> = Vec::new();
    for line in found {
        if is_decoration(&line) {
            merged += 1;
            continue;
        }
        match lines.last_mut() {
            Some((last, _)) if last.is_empty() && line.is_empty() => {}
            None if line.is_empty() => {}
            Some((last, times)) if *last == line => {
                *times += 1;
                merged += 1;
            }
            Some((last, times)) if same_progress(last, &line) => {
                *last = line;
                *times = 0;
                merged += 1;
            }
            _ => lines.push((line, 0)),
        }
    }
    let mut shown = Vec::new();
    for (line, times) in lines {
        shown.push(shortened(line));
        if times > 0 {
            shown.push(format!("[Repeated {times} more times]"));
        }
    }
    while shown.last().is_some_and(String::is_empty) {
        shown.pop();
    }
    let mut left_out = 0;
    if shown.iter().map(|line| line.len() + 1).sum::<usize>() > LONG {
        let keep = worth_showing(&shown);
        let mut parts = Vec::new();
        let mut gap = 0;
        for (line, keep) in shown.into_iter().zip(keep) {
            if !keep {
                gap += 1;
                left_out += 1;
                continue;
            }
            if gap > 0 {
                parts.push(format!("[... {gap} lines left out ...]"));
                gap = 0;
            }
            parts.push(line);
        }
        shown = parts;
    }
    Cleaned {
        text: shown.join("\n"),
        left_out,
        merged,
    }
}

/// Cleans the `text` of a page the Host read. The page stays as it was when
/// that would not make it shorter.
pub(crate) fn clean_page(page: &mut Value) {
    let Some(fields) = page.as_object_mut() else {
        return;
    };
    let mut side = |name: &str| {
        let side = fields.remove(name)?;
        u16::try_from(side.as_u64()?).ok()
    };
    let size = side("cols").zip(side("rows"));
    let Some(raw) = page["text"].as_str() else {
        return;
    };
    let cleaned = clean(raw, size);
    if cleaned.text == raw {
        return;
    }
    let mut short = page.clone();
    short["text"] = json!(cleaned.text);
    short["cleaned"] = json!(true);
    if cleaned.left_out + cleaned.merged > 0 {
        short["note"] = json!(format!(
            "{} lines left out, {} repeated or progress lines merged. raw=true with cursor {} returns the original.",
            cleaned.left_out, cleaned.merged, page["cursor"]
        ));
    }
    if short.to_string().len() < page.to_string().len() {
        *page = short;
    }
}

/// The tools of a Bot that return terminal output.
pub(crate) fn reads_terminal(tool: &str) -> bool {
    matches!(
        tool,
        "alera.read_terminal_output" | "alera.read_agent_output" | "alera.read_tab"
    )
}

/// Takes `raw` out of the arguments, which the Host does not know.
pub(crate) fn take_raw(tool: &str, args: &mut Value) -> Result<bool, &'static str> {
    if !reads_terminal(tool) {
        return Ok(false);
    }
    match args.as_object_mut().and_then(|args| args.remove("raw")) {
        None => Ok(false),
        Some(raw) => raw.as_bool().ok_or("raw must be boolean"),
    }
}

/// The answer of `tool` as the Bot gets it.
pub(crate) fn finish(tool: &str, raw: bool, mut answer: Value) -> Value {
    if !reads_terminal(tool) {
        return answer;
    }
    let page = match tool {
        "alera.read_tab" if answer["source"] == "retainedTerminalOutput" => &mut answer["output"],
        "alera.read_tab" => return answer,
        _ => &mut answer,
    };
    if raw {
        if let Some(fields) = page.as_object_mut() {
            fields.remove("cols");
            fields.remove("rows");
        }
    } else {
        clean_page(page);
    }
    answer
}

#[cfg(test)]
#[path = "terminal_output_cleaning_tests.rs"]
mod tests;
