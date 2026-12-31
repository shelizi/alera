//! Reads the model menu an Agent has open right now. Only the block between its
//! own title and its own key help counts. Earlier messages, an empty input and
//! the numbered lists of an answer look like rows too.
use super::first_agent_message::is_rule;
use super::terminal_model_choices::level_of;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Page {
    Agy,
    Devin,
    /// The short list of Codex, with a row that opens the full one.
    CodexQuick,
    CodexModel,
    CodexEffort {
        model: String,
    },
    /// Behind "More reasoning…".
    CodexAdvanced,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Row {
    pub selected: bool,
    pub current: bool,
    pub label: String,
    /// Devin shows the level in the row itself.
    pub level: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OpenPicker {
    pub page: Page,
    pub rows: Vec<Row>,
    pub above: bool,
    pub below: bool,
    /// The slider of Antigravity for the selected model.
    pub levels: Vec<&'static str>,
    pub level: Option<&'static str>,
    /// Fast Mode and Priority of Devin.
    pub modes: (bool, bool),
    pub free: bool,
}

const INPUT_MARKERS: [char; 4] = ['›', '>', '❭', '❯'];
const DEVIN_BAR: [char; 6] = ['◼', '◻', '■', '□', '←', '→'];

fn inner(line: &str) -> &str {
    let line = line.trim();
    let line = line.strip_prefix('│').unwrap_or(line);
    line.strip_suffix('│').unwrap_or(line).trim()
}

/// The key help may take several rows in a narrow Terminal. Below it is at most
/// the status of the Agent, never an input.
fn key_help(
    lines: &[String],
    begins: impl Fn(&str) -> bool,
    needs: &[&str],
) -> Option<(usize, usize)> {
    let start = lines
        .iter()
        .rposition(|line| begins(&inner(line).to_lowercase()))?;
    let mut said = String::new();
    let end = (start..lines.len().min(start + 4)).find(|at| {
        said.push_str(&inner(&lines[*at]).to_lowercase());
        said.push(' ');
        needs.iter().all(|need| said.contains(need))
    })?;
    let below: Vec<&str> = lines[end + 1..]
        .iter()
        .map(|line| inner(line))
        .filter(|line| !line.is_empty())
        .collect();
    let own = below.len() <= 3
        && !below
            .iter()
            .any(|line| line.starts_with(INPUT_MARKERS) || is_rule(line));
    own.then_some((start, end))
}

fn row(selected: bool, text: &str) -> Row {
    // A description begins after a gap.
    let mut label = text.split("  ").next().unwrap_or(text).trim();
    let mut current = false;
    while let Some((stem, note)) = label
        .strip_suffix(')')
        .and_then(|label| label.rsplit_once('('))
    {
        match note {
            "current" => current = true,
            "default" | "current, default" | "default, current" => {
                current |= note != "default";
            }
            _ => break,
        }
        label = stem.trim_end();
    }
    Row {
        selected,
        current,
        label: label.to_owned(),
        level: None,
    }
}

fn picker(page: Page, rows: Vec<Row>) -> Option<OpenPicker> {
    (!rows.is_empty()).then_some(OpenPicker {
        page,
        rows,
        above: false,
        below: false,
        levels: Vec::new(),
        level: None,
        modes: (false, false),
        free: false,
    })
}

fn agy(lines: &[String]) -> Option<OpenPicker> {
    static COUNT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\[(\d+)-(\d+) of (\d+) items?\]$").unwrap());
    let (help, _) = key_help(
        lines,
        |line| line.starts_with("keyboard:"),
        &["select", "go back"],
    )?;
    let title = lines[..help]
        .iter()
        .rposition(|line| inner(line) == "Switch Model")?;
    let block: Vec<&str> = lines[title + 1..help]
        .iter()
        .map(|line| inner(line))
        .collect();
    let (mut above, mut below) = (false, false);
    let mut rows = Vec::new();
    let mut in_list = true;
    for line in &block {
        if let Some(count) = COUNT.captures(line) {
            above |= &count[1] != "1";
            below |= count[2] != count[3];
        }
        above |= line.starts_with('↑') && line.ends_with("more above");
        below |= line.starts_with('↓') && line.ends_with("more below");
        in_list &= !line.starts_with("Effort") && !line.starts_with('[');
        let is_row = in_list
            && !line.is_empty()
            && !line.starts_with("Search:")
            && !line.starts_with(['↑', '↓'])
            && !is_rule(line);
        if is_row {
            let chosen = line.strip_prefix("> ");
            rows.push(row(chosen.is_some(), chosen.unwrap_or(line)));
        }
    }
    let mut found = OpenPicker {
        above,
        below,
        ..picker(Page::Agy, rows)?
    };
    if let Some(slider) = block.iter().position(|line| line.contains('◉')) {
        let knobs: Vec<char> = block[slider]
            .chars()
            .filter(|ch| matches!(*ch, '●' | '◉' | '○'))
            .collect();
        let labels = block[slider + 1..].iter().take(2).find_map(|line| {
            let words = line.split_whitespace();
            let levels: Option<Vec<&'static str>> = words.map(level_of).collect();
            levels.filter(|levels| levels.len() == knobs.len())
        });
        if let Some(labels) = labels {
            let at = knobs.iter().position(|knob| *knob == '◉');
            found.level = at.map(|at| labels[at]);
            found.levels = labels;
        }
    }
    Some(found)
}

fn codex(lines: &[String]) -> Option<OpenPicker> {
    static ROW: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(›\s*)?(\d+)\.\s+(\S.*)$").unwrap());
    const EFFORT: &str = "Select Reasoning Level for ";
    let (help, _) = key_help(
        lines,
        |line| line.contains("enter "),
        &["enter ", "esc", "back"],
    )?;
    let (title, page) = lines[..help]
        .iter()
        .enumerate()
        .rev()
        .find_map(|(at, line)| {
            let line = inner(line);
            let page = match line {
                "Select Model and Effort" => Page::CodexModel,
                "Select Model" => Page::CodexQuick,
                "Advanced Reasoning" => Page::CodexAdvanced,
                _ => Page::CodexEffort {
                    model: line.strip_prefix(EFFORT)?.trim().to_owned(),
                },
            };
            Some((at, page))
        })?;
    let mut rows = Vec::new();
    let mut above = false;
    let mut below = inner(&lines[help]).starts_with('↓');
    for line in &lines[title + 1..help] {
        let line = inner(line);
        if let Some(found) = ROW.captures(line) {
            above |= rows.is_empty() && &found[2] != "1";
            rows.push(row(found.get(1).is_some(), &found[3]));
        } else {
            above |= line.starts_with('↑');
            below |= line.starts_with('↓');
        }
    }
    Some(OpenPicker {
        above,
        below,
        ..picker(page, rows)?
    })
}

fn devin(lines: &[String]) -> Option<OpenPicker> {
    static MODES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(Fast Mode|Priority)\s+(On|Off)\b").unwrap());
    let (help, _) = key_help(
        lines,
        |line| line.contains("↑↓ select"),
        &["confirm", "esc cancel"],
    )?;
    let search = lines[..help].iter().rposition(|line| {
        let line = inner(line);
        line == "/" || line.starts_with("/ ")
    })?;
    let (mut above, mut below, mut free) = (false, false, false);
    let mut modes = (false, false);
    let mut rows = Vec::new();
    let mut in_list = true;
    for line in &lines[search + 1..help] {
        let line = inner(line);
        above |= line.contains("more above");
        below |= line.contains("more below");
        for mode in MODES.captures_iter(line) {
            in_list = false;
            let on = &mode[2] == "On";
            match &mode[1] {
                "Fast Mode" => modes.0 = on,
                _ => modes.1 = on,
            }
        }
        in_list &= !line.contains("more below");
        if !in_list {
            free |= line == "FREE" || line.starts_with("FREE ");
            continue;
        }
        if line.is_empty() || line.contains("more above") || is_rule(line) {
            continue;
        }
        let chosen = line.strip_prefix('┃');
        let text = chosen.unwrap_or(line).trim();
        let mut found = row(
            chosen.is_some(),
            text.split(DEVIN_BAR).next().unwrap_or(text),
        );
        if let Some((_, level)) = text.rsplit_once(DEVIN_BAR) {
            let level = level.trim().split("  ").next().unwrap_or_default();
            found.level = Some(level.to_owned());
        }
        rows.push(found);
    }
    Some(OpenPicker {
        above,
        below,
        modes,
        free,
        ..picker(Page::Devin, rows)?
    })
}

pub(super) fn open_picker(lines: &[String]) -> Option<OpenPicker> {
    agy(lines).or_else(|| codex(lines)).or_else(|| devin(lines))
}

/// Codex can ask one more question after a choice, such as where it applies in
/// Plan mode. Alera answers none of them, but does not leave them open either.
pub(super) fn menu_is_open(agent: &str, lines: &[String]) -> bool {
    open_picker(lines).is_some()
        || agent == "codex"
            && key_help(
                lines,
                |line| line.contains("enter "),
                &["enter ", "esc", "back"],
            )
            .is_some()
}

#[cfg(test)]
#[path = "terminal_model_picker_tests.rs"]
mod terminal_model_picker_tests;
