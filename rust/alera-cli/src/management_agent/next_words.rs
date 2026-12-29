//! A Bot ends its answer with a line that guesses what the user writes next.
//! It is taken out here, before anything stores, shows or posts the answer.
//! Only the last line of an answer counts, and an answer arrives in pieces, so
//! whatever may still become that line is held back until this is clear.
use super::{json, State};
use crate::management_bot_instructions::NEXT_MARK;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A longer line is an answer and no guess.
const MAX_GUESS: usize = 200;
/// Enough of a line to know a code block by.
const MAX_LINE_BYTES: usize = 1024;
/// Some Agents write the line in bold or as code.
const MARKUP: [char; 2] = ['*', '`'];

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ReplyEnd {
    /// Only a Bot is asked for the line.
    pub(super) on: bool,
    /// Said, but not told to anybody yet.
    held: String,
    /// Where the line ends in `held`, once another one began after it.
    marked: Option<usize>,
    /// The current line, and whether it certainly is an ordinary one.
    line: String,
    ordinary: bool,
    /// The code block that is open: its sign and how many of them.
    block: Option<(char, usize)>,
    guess: Option<String>,
    /// The last piece without its text, for telling what was held back.
    shape: Value,
}

enum Reading<'a> {
    Other,
    /// It can still become the line.
    Begun,
    Guess(&'a str),
}

fn read(line: &str) -> Reading<'_> {
    let text = line.trim_start_matches(' ');
    // Four spaces make a code block.
    if line.len() - text.len() > 3 {
        return Reading::Other;
    }
    let word = text.trim_start_matches(MARKUP);
    if text.len() - word.len() > 2 {
        return Reading::Other;
    }
    let Some(rest) = word.strip_prefix(NEXT_MARK) else {
        return if NEXT_MARK.starts_with(word) {
            Reading::Begun
        } else {
            Reading::Other
        };
    };
    let rest = rest.trim_start_matches(|c| c == ' ' || MARKUP.contains(&c));
    if rest.is_empty() {
        return Reading::Begun;
    }
    let Some(guess) = rest.strip_prefix([':', '：']) else {
        return Reading::Other;
    };
    if guess.chars().count() > MAX_GUESS {
        return Reading::Other;
    }
    Reading::Guess(guess)
}

fn clean(guess: &str) -> Option<String> {
    let mut text = guess.trim_matches(|c: char| c.is_whitespace() || MARKUP.contains(&c));
    for (open, close) in [('"', '"'), ('“', '”'), ('「', '」')] {
        let inner = text.strip_prefix(open).and_then(|t| t.strip_suffix(close));
        text = inner.unwrap_or(text);
    }
    let text = text.replace(char::is_control, " ");
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// The sign that opens or closes a code block, how often, and what follows.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let text = line.trim_start_matches(|c: char| c.is_whitespace() || c == '>');
    let sign = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = text.trim_start_matches(sign);
    let count = text.len() - rest.len();
    (count >= 3).then_some((sign, count, rest.trim()))
}

impl ReplyEnd {
    /// Takes the next piece and returns what may be told now.
    fn hear(&mut self, piece: &str) -> String {
        let mut told = String::new();
        for c in piece.chars() {
            if c == '\n' {
                self.end_line(&mut told);
                continue;
            }
            self.held.push(c);
            if self.line.len() < MAX_LINE_BYTES {
                self.line.push(c);
            }
            if c.is_whitespace() && self.line.trim().is_empty() {
                continue;
            }
            self.guess = None;
            // More follows, so the line before was not the last one.
            if let Some(end) = self.marked.take() {
                told.extend(self.held.drain(..end));
            }
            self.ordinary =
                self.ordinary || self.block.is_some() || matches!(read(&self.line), Reading::Other);
            if self.ordinary {
                told.push_str(&std::mem::take(&mut self.held));
            }
        }
        told
    }

    fn end_line(&mut self, told: &mut String) {
        let line = std::mem::take(&mut self.line);
        let ordinary = std::mem::take(&mut self.ordinary);
        if !line.trim().is_empty() {
            if !ordinary && matches!(read(&line), Reading::Guess(_)) {
                self.marked = Some(self.held.len());
            } else {
                told.push_str(&std::mem::take(&mut self.held));
            }
            self.block = match (self.block, fence(&line)) {
                (None, Some((sign, count, info))) if sign == '~' || !info.contains('`') => {
                    Some((sign, count))
                }
                (Some((open, least)), Some((sign, count, "")))
                    if sign == open && count >= least =>
                {
                    None
                }
                (block, _) => block,
            };
        }
        // Kept as well, or the answer would end with empty lines.
        self.held.push('\n');
    }

    /// Nothing more belongs to this answer. Returns what was held back and is
    /// ordinary text after all. An answer that was cut off may end within the
    /// mark, which is no text for anybody.
    fn end(&mut self, cut: bool) -> String {
        let mut held = std::mem::take(&mut self.held);
        let line = match self.marked.take() {
            Some(end) => {
                held.truncate(end);
                held.rsplit('\n').next().unwrap_or_default().to_owned()
            }
            None if self.ordinary || self.block.is_some() => String::new(),
            None => std::mem::take(&mut self.line),
        };
        self.line.clear();
        self.ordinary = false;
        self.block = None;
        match read(&line) {
            Reading::Guess(guess) => {
                self.guess = clean(guess);
                String::new()
            }
            Reading::Begun if cut && line.contains("ALERA_N") => String::new(),
            _ => held,
        }
    }
}

impl State {
    /// What of these words may be told now, if anything.
    pub(super) fn hear_reply(&mut self, mut update: Value) -> Option<Value> {
        let reply = &mut self.reported.reply;
        let Some(text) = update["content"]["text"].as_str().filter(|_| reply.on) else {
            return Some(update);
        };
        let told = reply.hear(text);
        update["content"]["text"] = json!("");
        reply.shape = update.clone();
        update["content"]["text"] = json!(told);
        (!told.is_empty()).then_some(update)
    }

    /// Call before the event that ends an answer, such as the use of a tool.
    pub(super) fn end_reply(&mut self, replay: bool, cut: bool) {
        let held = self.reported.reply.end(cut);
        if held.is_empty() {
            return;
        }
        let mut update = self.reported.reply.shape.clone();
        update["content"]["text"] = json!(held);
        let mut event = json!({"kind":"update","update":update});
        if replay {
            event["replay"] = json!(true);
        }
        self.push(event);
    }

    /// The guess at the end of the last answer. It counts only once.
    pub(super) fn take_guess(&mut self) -> Option<String> {
        self.reported.reply.guess.take()
    }
}

#[cfg(test)]
#[path = "next_words_tests.rs"]
mod tests;
