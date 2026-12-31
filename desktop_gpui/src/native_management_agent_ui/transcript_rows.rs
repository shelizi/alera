//! Which transcript rows exist. Pure, so folding can be tested without a window.
use super::*;
use alera_gpui_desktop::management_reminder::{begins_all_well, is_all_well};
use std::collections::{HashMap, HashSet};

/// Bounds one run, so a long history never builds every call in one element.
const MAX_TOOL_RUN: usize = 24;

/// Between messages, and around the bar and the changes of a turn.
pub(super) const BLOCK_GAP: f32 = 16.;
/// Between the steps of one turn.
pub(super) const STEP_GAP: f32 = 8.;

/// How a turn is going, or how it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TurnState {
    Running,
    Done,
    Interrupted,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowKind {
    Message,
    /// Tool calls and the thoughts between them.
    Tools,
    /// What the Agent considered, as one quiet line.
    Thought,
    /// Directly below the message that began the turn.
    Turn {
        state: TurnState,
        elapsed_ms: Option<u64>,
        /// None when nothing is hidden.
        open: Option<bool>,
    },
    /// The files a finished turn changed.
    Changes,
    /// The workers a turn started.
    Workers,
    /// A whole turn that Alera began and that had nothing to tell.
    Routine {
        elapsed_ms: Option<u64>,
        open: bool,
    },
    /// Several of them in a row.
    Routines { count: usize, open: bool },
    /// The words Alera sent, below an opened line.
    Reminder,
}

impl RowKind {
    /// Stands for messages of its turn instead of showing them.
    pub fn is_summary(self) -> bool {
        matches!(
            self,
            Self::Turn { .. }
                | Self::Changes
                | Self::Workers
                | Self::Routine { .. }
                | Self::Routines { .. }
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TranscriptRow {
    pub kind: RowKind,
    pub range: std::ops::Range<usize>,
    /// Follows event identity, so a row keeps its state while pages shift it.
    pub key: String,
    /// A run of tools that still grows.
    pub live: bool,
    /// The last words of a response that is over.
    pub ends_answer: bool,
    /// Space below this row.
    pub gap: f32,
}

impl TranscriptRow {
    /// Whether this row shows the message itself.
    pub fn covers(&self, index: usize) -> bool {
        !self.kind.is_summary() && self.range.contains(&index)
    }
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

fn turn_state(reason: &str) -> TurnState {
    match reason {
        "end_turn" => TurnState::Done,
        "cancelled" | "interrupted" => TurnState::Interrupted,
        _ => TurnState::Failed,
    }
}

/// Where the thoughts at the end of a running turn begin. The activity line
/// stands for them until something follows.
pub(super) fn live_thoughts(messages: &[ManagementMessage]) -> usize {
    messages
        .iter()
        .rposition(|message| message.kind != "Thought")
        .map_or(0, |at| at + 1)
}

fn generation(message: &ManagementMessage) -> Option<&str> {
    let key = message
        .tool
        .as_ref()
        .map_or(message.key.as_str(), |tool| tool.key.as_str());
    let (generation, _) = key.split_once(':')?;
    (!generation.is_empty()).then_some(generation)
}

/// The key that keeps the line of a quiet turn open.
pub(super) fn routine_key(notice: &ManagementMessage) -> String {
    format!("routine:{}", notice.key)
}

/// Answers that only say that there is nothing to tell, and the turns that
/// consist of nothing else: from their message to the index of their end.
/// Only below a message of Alera; a message of the user ends that.
fn quiet_turns(
    messages: &[ManagementMessage],
    live: bool,
    is_worker: &dyn Fn(&str) -> bool,
) -> (HashSet<usize>, HashMap<usize, usize>) {
    let mut silent = HashSet::new();
    let mut quiet = HashMap::new();
    let (mut notice, mut plain, mut said) = (None, true, false);
    for (at, message) in messages.iter().enumerate() {
        if message.starts_turn() {
            notice = (message.kind == "Notice").then_some(at);
            (plain, said) = (true, false);
            continue;
        }
        let Some(began) = notice else {
            continue;
        };
        if let Some(reason) = turn_end(message) {
            if plain && said && reason == "end_turn" {
                quiet.insert(began, at);
            }
            notice = None;
        } else if message.kind == "Agent"
            && (is_all_well(&message.text)
                || live && at + 1 == messages.len() && begins_all_well(&message.text))
        {
            silent.insert(at);
            said = true;
        } else if message.kind != "Thought"
            && message
                .tool
                .as_ref()
                .is_none_or(|tool| !tool.files.is_empty())
            || message.action_id.as_deref().is_some_and(is_worker)
        {
            plain = false;
        }
    }
    (silent, quiet)
}

struct Rows<'a> {
    messages: &'a [ManagementMessage],
    /// Whether an action started a worker that has a card.
    is_worker: &'a dyn Fn(&str) -> bool,
    rows: Vec<TranscriptRow>,
    silent: HashSet<usize>,
    /// From the message of a quiet turn to its end.
    quiet: HashMap<usize, usize>,
}

impl Rows<'_> {
    fn push(&mut self, kind: RowKind, range: std::ops::Range<usize>, key: String) {
        self.rows.push(TranscriptRow {
            kind,
            range,
            key,
            live: false,
            ends_answer: false,
            gap: BLOCK_GAP,
        });
    }

    fn starts_worker(&self, index: usize) -> bool {
        let action = self.messages[index].action_id.as_deref();
        action.is_some_and(self.is_worker)
    }

    fn workers(&mut self, start: usize, end: usize) {
        if let Some(first) = (start..end).find(|index| self.starts_worker(*index)) {
            let key = format!("workers:{}", self.messages[first].key);
            self.push(RowKind::Workers, start..end, key);
        }
    }

    /// `last` is the message that ends the answer.
    fn message(&mut self, index: usize, last: Option<usize>) {
        if self.silent.contains(&index) {
            return;
        }
        let key = format!("message:{}", self.messages[index].key);
        self.push(RowKind::Message, index..index + 1, key);
        self.rows.last_mut().unwrap().ends_answer = last == Some(index);
    }

    fn work(&mut self, mut start: usize, end: usize, last: Option<usize>, live: bool) {
        let messages = self.messages;
        while start < end {
            if self.starts_worker(start) || self.silent.contains(&start) {
                start += 1;
                continue;
            }
            let first = &messages[start];
            let mut next = start + 1;
            let kind = if first.tool.is_some() {
                let run = generation(first);
                let limit = end.min(start + MAX_TOOL_RUN);
                for (index, message) in messages.iter().enumerate().take(limit).skip(next) {
                    if run.is_none() || generation(message) != run {
                        break;
                    }
                    if message.tool.is_some() {
                        next = index + 1;
                    } else if message.kind != "Thought" {
                        break;
                    }
                }
                RowKind::Tools
            } else if first.kind == "Thought" {
                while next < end && messages[next].kind == "Thought" {
                    next += 1;
                }
                RowKind::Thought
            } else {
                self.message(start, last);
                start = next;
                continue;
            };
            self.push(kind, start..next, format!("message:{}", first.key));
            self.rows.last_mut().unwrap().live = live && next == end;
            start = next;
        }
    }

    /// The last words from `start`, or `end..end` when nothing was said.
    fn answer(&self, start: usize, end: usize) -> std::ops::Range<usize> {
        let said = |index: &usize| self.messages[*index].kind == "Agent";
        let Some(last) = (start..end).rev().find(said) else {
            return end..end;
        };
        let words = (start..=last).rev().take_while(said).count();
        last + 1 - words..last + 1
    }

    fn turn(&mut self, start: usize, finish: usize, is_open: &dyn Fn(&str) -> bool) {
        let messages = self.messages;
        let end = &messages[finish];
        let reason = turn_end(end).unwrap_or_default();
        let state = turn_state(reason);
        let answer = self.answer(start, finish);
        let last = answer.clone().next_back();
        let shown = (start..finish)
            .filter(|index| {
                answer.contains(index) && !self.silent.contains(index)
                    || messages[*index].kind == "Status" && !self.starts_worker(*index)
            })
            .collect::<Vec<_>>();
        let carded = (start..finish)
            .filter(|index| self.starts_worker(*index) || self.silent.contains(index))
            .count();
        let hides = shown.len() + carded < finish - start;
        let key = format!("turn:{}", end.key);
        let open = hides && is_open(&key);
        if hides || end.elapsed_ms.is_some() || state == TurnState::Interrupted {
            let kind = RowKind::Turn {
                state,
                elapsed_ms: end.elapsed_ms,
                open: hides.then_some(open),
            };
            self.push(kind, start..finish, key);
        }
        if open {
            self.work(start, finish, last, false);
        } else {
            for index in shown {
                self.message(index, last);
            }
        }
        let changed = |message: &ManagementMessage| {
            message
                .tool
                .as_ref()
                .is_some_and(|tool| !tool.files.is_empty())
        };
        if messages[start..finish].iter().any(changed) {
            let key = format!("changes:{}", end.key);
            self.push(RowKind::Changes, start..finish, key);
        }
        self.workers(start, finish);
        // The bar already says that a turn ended or was stopped by a person.
        if !matches!(reason, "end_turn" | "cancelled") {
            self.message(finish, None);
        }
    }

    /// The line of the quiet turn that begins at `first`, or one line for all
    /// quiet routine turns that follow each other from there. Returns the last
    /// message the line stands for.
    fn quiet_line(&mut self, first: usize, is_open: &dyn Fn(&str) -> bool) -> usize {
        let messages = self.messages;
        let routine = |at: usize| {
            let reminder = messages[at].reminder.as_ref();
            reminder.is_some_and(|reminder| reminder.routine())
        };
        let mut turns = vec![(first, self.quiet[&first])];
        while routine(first) {
            let next = turns[turns.len() - 1].1 + 1;
            match self.quiet.get(&next) {
                Some(finish) if routine(next) => turns.push((next, *finish)),
                _ => break,
            }
        }
        let last = turns[turns.len() - 1].1;
        let group = |at: usize| format!("group:{}", routine_key(&messages[at]));
        if turns.len() > 1 {
            // Any member keeps the line open when a turn joins it.
            let open = turns.iter().any(|(at, _)| is_open(&group(*at)));
            let kind = RowKind::Routines {
                count: turns.len(),
                open,
            };
            self.push(kind, first..last + 1, group(first));
            if !open {
                return last;
            }
        }
        for (at, finish) in turns {
            let key = routine_key(&messages[at]);
            let open = is_open(&key);
            let kind = RowKind::Routine {
                elapsed_ms: messages[finish].elapsed_ms,
                open,
            };
            self.push(kind, at..finish + 1, key);
            if open {
                let key = format!("message:{}", messages[at].key);
                self.push(RowKind::Reminder, at..at + 1, key);
                self.work(at + 1, finish, None, false);
            }
        }
        last
    }

    /// Messages of a turn whose end is not known.
    fn unfinished(&mut self, start: usize, end: usize) {
        let last = self.answer(start, end).next_back();
        self.work(start, end, last, false);
        self.workers(start, end);
    }

    fn is_step(&self, row: &TranscriptRow) -> bool {
        match row.kind {
            RowKind::Tools | RowKind::Thought | RowKind::Reminder => true,
            RowKind::Message => {
                let message = &self.messages[row.range.start];
                !message.starts_turn() && message.kind != "Status"
            }
            _ => false,
        }
    }

    fn space(&mut self) {
        for index in 1..self.rows.len() {
            let (row, next) = (&self.rows[index - 1], &self.rows[index]);
            let step = match row.kind {
                RowKind::Turn { state, open, .. } => {
                    open == Some(true) || state == TurnState::Running
                }
                RowKind::Routine { open: true, .. }
                | RowKind::Routines { open: true, .. }
                | RowKind::Reminder => true,
                _ => self.is_step(row) && !row.ends_answer,
            };
            let quiet = |kind| matches!(kind, RowKind::Routine { .. } | RowKind::Routines { .. });
            let lines = quiet(row.kind) && (quiet(next.kind) || step);
            // The actions below a message already keep the bar away from it.
            if matches!(next.kind, RowKind::Turn { .. })
                || lines
                || step && self.is_step(next)
            {
                self.rows[index - 1].gap = STEP_GAP;
            }
        }
    }
}

/// A turn that is over shows its last words, and its bar opens the rest. With
/// `live`, the last turn is still running. The lines of actions that started a
/// worker become one row of cards below the answer.
pub(super) fn transcript_rows(
    messages: &[ManagementMessage],
    live: bool,
    is_open: &dyn Fn(&str) -> bool,
    is_worker: &dyn Fn(&str) -> bool,
) -> Vec<TranscriptRow> {
    let (silent, quiet) = quiet_turns(messages, live, is_worker);
    let mut rows = Rows {
        silent,
        quiet,
        messages,
        is_worker,
        rows: Vec::with_capacity(messages.len()),
    };
    let mut start = 0;
    for (index, message) in messages.iter().enumerate() {
        // Already part of the line of a quiet turn.
        if index < start {
            continue;
        }
        if message.starts_turn() {
            rows.unfinished(start, index);
            if rows.quiet.contains_key(&index) {
                start = rows.quiet_line(index, is_open) + 1;
            } else {
                rows.message(index, None);
                start = index + 1;
            }
        } else if turn_end(message).is_some() {
            rows.turn(start, index, is_open);
            start = index + 1;
        }
    }
    if live {
        let before = start.checked_sub(1).map(|at| &messages[at]);
        if start < messages.len() || before.is_some_and(ManagementMessage::starts_turn) {
            let kind = RowKind::Turn {
                state: TurnState::Running,
                elapsed_ms: None,
                open: None,
            };
            let key = before.map_or("first", |message| message.key.as_str());
            rows.push(kind, start..start, format!("live:{key}"));
        }
        rows.work(start, live_thoughts(messages).max(start), None, true);
        rows.workers(start, messages.len());
    } else {
        rows.unfinished(start, messages.len());
    }
    rows.space();
    rows.rows
}

pub(super) fn duration_text(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!(
            "{}h {}m {}s",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        ),
    }
}

/// What the bar of a turn says.
pub(super) fn turn_label(locale: UiLocale, state: TurnState, elapsed_ms: Option<u64>) -> String {
    let (timed, plain) = match state {
        TurnState::Running => ("Working for {duration}", "Working…"),
        TurnState::Done => ("Worked for {duration}", "Show work"),
        TurnState::Interrupted => ("Interrupted after {duration}", "Interrupted"),
        TurnState::Failed => ("Failed after {duration}", "Failed"),
    };
    match elapsed_ms {
        Some(ms) => chat_template(locale, timed, "duration", &duration_text(ms)),
        None => chat_text(locale, plain),
    }
}

#[cfg(test)]
#[path = "transcript_rows_test.rs"]
mod tests;
