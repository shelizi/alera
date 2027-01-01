//! The changes of one proposal, each accepted or discarded on its own. The
//! rules are in `docs/chat-editor-context-20261231.md` and the test data,
//! `hunks.json`, is shared with the classic app.
//!
//! Lines are the text split at `\n`, so a `\r` stays with its line and joining
//! them gives the text back.
use crate::editor::utf16_to_byte;
use crate::editor_assist::edit_insertion;
use serde_json::Value;

const CONTEXT: usize = 3;

/// `removed` lines from `line`, counted from 0, give way to `added` ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub line: usize,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

fn plain(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

fn lines_of(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_owned).collect()
}

/// Where `part` is in `lines`, when that is one place.
fn only_place(lines: &[&str], part: &[&str]) -> Option<usize> {
    if part.is_empty() || part.len() > lines.len() {
        return None;
    }
    let mut places = lines
        .windows(part.len())
        .enumerate()
        .filter(|(_, window)| *window == part)
        .map(|(at, _)| at);
    let first = places.next()?;
    places.next().is_none().then_some(first)
}

/// A change the editor assistant proposed with `alera.propose_edit`: either a
/// text for the selection or the cursor, or edits of other places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditProposal {
    Text(String),
    /// The old text and what replaces it.
    Edits(Vec<(String, String)>),
}

impl EditProposal {
    /// `None` when `json` is no proposal.
    pub fn read(json: &Value) -> Option<Self> {
        if let Some(text) = json["text"].as_str() {
            return Some(Self::Text(text.to_owned()));
        }
        let edits = json["edits"].as_array()?.iter();
        let edits = edits.filter_map(|edit| {
            Some((
                edit["old"].as_str()?.to_owned(),
                edit["new"].as_str()?.to_owned(),
            ))
        });
        Some(Self::Edits(edits.collect()))
    }

    /// What there is to copy when it cannot be applied.
    pub fn copy_text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Edits(edits) => {
                let added: Vec<&str> = edits.iter().map(|(_, new)| new.as_str()).collect();
                added.join("\n")
            }
        }
    }
}

/// What `text` would become with `proposal`, its text going from `start` to
/// `end` (UTF-16). `None` when an edit is not there exactly once or two of them
/// overlap.
pub fn edit_result(
    text: &str,
    start: usize,
    end: usize,
    proposal: &EditProposal,
) -> Option<String> {
    let edits = match proposal {
        EditProposal::Text(replacement) => {
            let inserted = edit_insertion(text, start, end, replacement);
            let mut result = text.to_owned();
            let range = utf16_to_byte(text, start)..utf16_to_byte(text, end);
            result.replace_range(range, &inserted);
            return Some(result);
        }
        EditProposal::Edits(edits) => edits,
    };
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let adapted = |part: &str| part.replace("\r\n", "\n").replace('\n', newline);
    let mut parts: Vec<(usize, usize, String)> = Vec::new();
    for (old, new) in edits {
        let old = adapted(old);
        let first = old.chars().next()?;
        let at = text.find(&old)?;
        if text[at + first.len_utf8()..].contains(&old) {
            return None;
        }
        parts.push((at, at + old.len(), adapted(new)));
    }
    if parts.is_empty() {
        return None;
    }
    parts.sort_by_key(|part| std::cmp::Reverse(part.0));
    let mut result = text.to_owned();
    let mut above = text.len();
    for (from, to, new) in parts {
        if to > above {
            return None;
        }
        above = from;
        result.replace_range(from..to, &new);
    }
    Some(result)
}

/// The places where `after` differs from `before`.
pub fn edit_hunks(before: &str, after: &str) -> Vec<Hunk> {
    let a = lines_of(before);
    let b = lines_of(after);
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (n, m) = (a.len() - head - tail, b.len() - head - tail);
    if n == 0 && m == 0 {
        return Vec::new();
    }
    // A rewrite this large is one change.
    if n.saturating_mul(m) > 4_000_000 {
        return vec![Hunk {
            line: head,
            removed: a[head..head + n].to_vec(),
            added: b[head..head + m].to_vec(),
        }];
    }
    let (x, y) = (&a[head..head + n], &b[head..head + m]);
    // How many lines the rest of both have in common.
    let mut common = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            common[at(i, j)] = if x[i] == y[j] {
                common[at(i + 1, j + 1)] + 1
            } else {
                common[at(i + 1, j)].max(common[at(i, j + 1)])
            };
        }
    }
    let mut hunks = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && x[i] == y[j] {
            i += 1;
            j += 1;
            continue;
        }
        let (from_i, from_j) = (i, j);
        while (i < n || j < m) && !(i < n && j < m && x[i] == y[j]) {
            if j >= m || i < n && common[at(i + 1, j)] >= common[at(i, j + 1)] {
                i += 1;
            } else {
                j += 1;
            }
        }
        hunks.push(Hunk {
            line: head + from_i,
            removed: x[from_i..i].to_vec(),
            added: y[from_j..j].to_vec(),
        });
    }
    hunks
}

fn with(text: &str, hunk: &Hunk, line: usize) -> String {
    let mut lines = lines_of(text);
    lines.splice(line..line + hunk.removed.len(), hunk.added.iter().cloned());
    lines.join("\n")
}

/// The changes of a proposal that still wait, in the text they were made for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditReview {
    pub base: String,
    pub hunks: Vec<Hunk>,
}

impl EditReview {
    /// `None` when `proposal` cannot be placed in `text`.
    pub fn of(text: &str, start: usize, end: usize, proposal: &EditProposal) -> Option<Self> {
        let result = edit_result(text, start, end, proposal)?;
        Some(Self {
            base: text.to_owned(),
            hunks: edit_hunks(text, &result),
        })
    }

    /// The line of `current` where each change belongs, `None` where that
    /// cannot be told for certain: its surroundings have to occur once in the
    /// text it was made for and once in `current`, and no two may meet.
    pub fn places(&self, current: &str) -> Vec<Option<usize>> {
        if current == self.base {
            return self.hunks.iter().map(|hunk| Some(hunk.line)).collect();
        }
        let was: Vec<&str> = self.base.split('\n').map(plain).collect();
        let now: Vec<&str> = current.split('\n').map(plain).collect();
        let found: Vec<Option<usize>> = self
            .hunks
            .iter()
            .map(|hunk| {
                let end = hunk.line + hunk.removed.len();
                let from = hunk.line.saturating_sub(CONTEXT);
                let around = &was[from..(end + CONTEXT).min(was.len())];
                only_place(&was, around)?;
                Some(only_place(&now, around)? + hunk.line - from)
            })
            .collect();
        let met = |i: usize, a: usize| {
            found.iter().enumerate().any(|(j, b)| {
                b.is_some_and(|b| {
                    j != i
                        && (a == b
                            || a < b + self.hunks[j].removed.len()
                                && b < a + self.hunks[i].removed.len())
                })
            })
        };
        found
            .iter()
            .enumerate()
            .map(|(i, a)| a.filter(|a| !met(i, *a)))
            .collect()
    }

    pub fn line_in(&self, current: &str, index: usize) -> Option<usize> {
        self.places(current).get(index).copied().flatten()
    }

    /// `current` with change `index` made, and what then still waits.
    pub fn accept(&self, current: &str, index: usize) -> Option<(String, Self)> {
        let line = self.line_in(current, index)?;
        let hunk = &self.hunks[index];
        let hunks = self
            .hunks
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .map(|(_, one)| {
                let mut one = one.clone();
                if one.line >= hunk.line {
                    one.line = one.line + hunk.added.len() - hunk.removed.len();
                }
                one
            })
            .collect();
        let base = with(&self.base, hunk, hunk.line);
        Some((with(current, hunk, line), Self { base, hunks }))
    }

    /// `current` with every change that waits, or `None` when one has no place.
    pub fn accept_all(&self, current: &str) -> Option<String> {
        let mut places = self
            .places(current)
            .into_iter()
            .zip(&self.hunks)
            .map(|(line, hunk)| Some((line?, hunk)))
            .collect::<Option<Vec<_>>>()?;
        places.sort_by_key(|place| std::cmp::Reverse(place.0));
        let mut text = current.to_owned();
        for (line, hunk) in places {
            text = with(&text, hunk, line);
        }
        Some(text)
    }

    pub fn discard(&self, index: usize) -> Self {
        let mut rest = self.clone();
        if index < rest.hunks.len() {
            rest.hunks.remove(index);
        }
        rest
    }
}

/// The one part of `before` to replace so that it reads `after`: UTF-16
/// offsets and the new text.
pub fn edit_splice(before: &str, after: &str) -> (usize, usize, String) {
    let a: Vec<u16> = before.encode_utf16().collect();
    let b: Vec<u16> = after.encode_utf16().collect();
    let low = |text: &[u16], at: usize| text.get(at).is_some_and(|unit| unit & 0xfc00 == 0xdc00);
    let mut start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    // Never inside a character.
    if start > 0 && (low(&a, start) || low(&b, start)) {
        start -= 1;
    }
    let mut tail = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    if tail > 0 && low(&a, a.len() - tail) {
        tail -= 1;
    }
    let inserted = String::from_utf16_lossy(&b[start..b.len() - tail]);
    (start, a.len() - tail, inserted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunks_match_the_classic_app() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../packages/alera_management/test/fixtures/editor_assist/hunks.json");
        let cases: Vec<Value> =
            serde_json::from_str(&std::fs::read_to_string(path).expect("shared fixtures")).unwrap();
        let strings = |value: &Value| -> Vec<String> {
            let items = value.as_array().unwrap().iter();
            items
                .map(|line| line.as_str().unwrap().to_owned())
                .collect()
        };
        for case in cases {
            let text = case["text"].as_str().unwrap();
            let number = |key: &str| case[key].as_u64().unwrap() as usize;
            let proposal = EditProposal::read(&case["proposal"]).unwrap();
            let result = edit_result(text, number("start"), number("end"), &proposal);
            assert_eq!(result.as_deref(), case["result"].as_str(), "{case}");
            let Some(result) = result else {
                continue;
            };
            let expected: Vec<Hunk> = case["hunks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|hunk| Hunk {
                    line: hunk["line"].as_u64().unwrap() as usize,
                    removed: strings(&hunk["removed"]),
                    added: strings(&hunk["added"]),
                })
                .collect();
            assert_eq!(edit_hunks(text, &result), expected, "{case}");
        }
    }

    #[test]
    fn changes_are_accepted_one_by_one_without_overwriting_newer_text() {
        let edits = [("b", "B\nB2"), ("j", "J")];
        let edits = edits.map(|(old, new)| (old.to_owned(), new.to_owned()));
        let proposal = EditProposal::Edits(edits.to_vec());
        let text = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n";
        let review = EditReview::of(text, 0, 0, &proposal).unwrap();
        let (first, rest) = review.accept(text, 0).unwrap();
        assert_eq!(rest.line_in(&first, 0), Some(10));
        let (both, none) = rest.accept(&first, 0).unwrap();
        assert!(none.hunks.is_empty());
        assert_eq!(review.accept_all(text), Some(both));
        assert_eq!(review.accept_all("a\nb\nc\nd\ne\nf\ng\nh\ni\nnew\n"), None);
    }

    #[test]
    fn places_match_the_classic_app() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../packages/alera_management/test/fixtures/editor_assist/places.json");
        let cases: Vec<Value> =
            serde_json::from_str(&std::fs::read_to_string(path).expect("shared fixtures")).unwrap();
        for case in cases {
            let text = |key: &str| case[key].as_str().unwrap();
            let base = text("base");
            let proposal = EditProposal::read(&case["proposal"]).unwrap();
            let review = EditReview::of(base, 0, 0, &proposal).unwrap();
            let expected: Vec<Option<usize>> = case["places"]
                .as_array()
                .unwrap()
                .iter()
                .map(|line| line.as_u64().map(|line| line as usize))
                .collect();
            assert_eq!(review.places(text("current")), expected, "{case}");
            assert_eq!(
                review.accept_all(text("current")).as_deref(),
                case["accepted"].as_str(),
                "{case}"
            );
        }
    }

    #[test]
    fn the_part_to_replace_never_cuts_a_character() {
        assert_eq!(edit_splice("a😀b", "a😁b"), (1, 3, "😁".to_owned()));
        assert_eq!(edit_splice("ab", "ab"), (2, 2, String::new()));
    }
}
