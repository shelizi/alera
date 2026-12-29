//! File names in the words of a message that lead to a file. The Host says
//! which names it found, and this finds them in the words again.
use crate::{
    management_markdown::{Block, Inline, InlineStyle},
    worktree_review::place_text,
};
use serde_json::Value;
use std::{ops::Range, path::PathBuf, sync::Arc};

/// A file that a name may mean.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LinkedFile {
    pub name: String,
    pub path: PathBuf,
    /// Below its worktree, or the whole path outside of all.
    pub shown: String,
    /// `project › worktree`, or empty outside of all.
    pub place: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileLink {
    /// Exactly as it stands in the message, with the line.
    pub text: String,
    pub line: Option<usize>,
    /// Found where the Agent works.
    near: bool,
    /// There are more files of that name than these.
    pub more: bool,
    pub files: Vec<LinkedFile>,
}

pub type FileLinks = Vec<Arc<FileLink>>;

impl LinkedFile {
    fn read(value: &Value) -> Option<Self> {
        let known = |key: &str| value[key].as_str().filter(|text| !text.is_empty());
        let path = known("path")?;
        let shown = known("shown").unwrap_or(path);
        let name = known("name").or_else(|| shown.rsplit(['/', '\\']).next());
        let part = |key| known(key).unwrap_or_default();
        Some(Self {
            name: name.unwrap_or(shown).to_owned(),
            path: path.into(),
            shown: shown.to_owned(),
            place: place_text(None, part("project"), part("worktree"), None),
        })
    }
}

impl FileLink {
    fn read(value: &Value) -> Option<Self> {
        let files = value["files"].as_array()?.iter();
        let files = files.filter_map(LinkedFile::read).collect::<Vec<_>>();
        let text = value["text"].as_str().filter(|text| !text.is_empty())?;
        let line = value["line"].as_u64().filter(|line| *line > 0);
        (!files.is_empty()).then(|| Self {
            text: text.to_owned(),
            line: line.and_then(|line| line.try_into().ok()),
            near: value["near"] == true,
            more: value["more"] == true,
            files,
        })
    }

    /// The file that a click opens. None when someone has to choose, which is
    /// always so when it was only found where the Agent does not work.
    pub fn only(&self) -> Option<&LinkedFile> {
        match self.files.as_slice() {
            [file] if self.near && !self.more => Some(file),
            _ => None,
        }
    }
}

/// An older Host tells of none.
pub fn read_file_links(value: &Value) -> FileLinks {
    let links = value.as_array().into_iter().flatten();
    links.filter_map(FileLink::read).map(Arc::new).collect()
}

fn in_a_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

/// Where the names stand, in order. Nothing inside `taken` counts.
fn find(
    text: &str,
    links: &[Arc<FileLink>],
    taken: &[Range<usize>],
) -> Vec<(Range<usize>, Arc<FileLink>)> {
    let mut longest = links.iter().collect::<Vec<_>>();
    longest.sort_by_key(|link| std::cmp::Reverse(link.text.len()));
    let mut found: Vec<(Range<usize>, Arc<FileLink>)> = Vec::new();
    for link in longest {
        for (start, words) in text.match_indices(&link.text) {
            let place = start..start + words.len();
            // Words of other scripts often touch a name without a space.
            let before = text[..place.start].chars().next_back();
            let after = text[place.end..].chars().next();
            let whole = !before.is_some_and(|c| in_a_name(c) || matches!(c, '/' | '\\' | '.'))
                && !after.is_some_and(in_a_name);
            let mut others = taken.iter().chain(found.iter().map(|(place, _)| place));
            if whole && others.all(|other| place.end <= other.start || other.end <= place.start) {
                found.push((place, link.clone()));
            }
        }
    }
    found.sort_by_key(|(place, _)| place.start);
    found
}

/// The fenced code blocks of a text that is shown as it was written.
fn fences(text: &str) -> Vec<Range<usize>> {
    let mut all = Vec::new();
    let mut open: Option<(usize, char, usize)> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let end = at + line.len();
        let words = line.trim();
        let mark = words.chars().next().filter(|c| matches!(c, '`' | '~'));
        let length = mark.map_or(0, |mark| words.chars().take_while(|c| *c == mark).count());
        match (open, mark) {
            (None, Some(mark)) if length >= 3 && !words[length..].contains('`') => {
                open = Some((at, mark, length));
            }
            (Some((start, opened, least)), Some(mark))
                if mark == opened && length >= least && words.len() == length =>
            {
                all.push(start..end);
                open = None;
            }
            _ => {}
        }
        at = end;
    }
    all.extend(open.map(|(start, ..)| start..text.len()));
    all
}

/// The names in a text without Markdown.
pub fn links_in_text(text: &str, links: &[Arc<FileLink>]) -> Vec<(Range<usize>, Arc<FileLink>)> {
    if links.is_empty() {
        return Vec::new();
    }
    find(text, links, &fences(text))
}

/// Lets these words look like a link and keeps what else they are.
fn look_like_link(spans: &mut Vec<(Range<usize>, InlineStyle)>, words: &Range<usize>) {
    let link = |style: InlineStyle| InlineStyle {
        link: true,
        ..style
    };
    let mut next = Vec::with_capacity(spans.len() + 2);
    let mut plain = words.start;
    for (span, style) in spans.drain(..) {
        let within = span.start.max(words.start)..span.end.min(words.end);
        if within.is_empty() {
            next.push((span, style));
            continue;
        }
        if plain < within.start {
            next.push((plain..within.start, link(InlineStyle::default())));
        }
        plain = within.end;
        if span.start < within.start {
            next.push((span.start..within.start, style));
        }
        next.push((within.clone(), link(style)));
        if within.end < span.end {
            next.push((within.end..span.end, style));
        }
    }
    if plain < words.end {
        next.push((plain..words.end, link(InlineStyle::default())));
    }
    next.sort_by_key(|(span, _)| span.start);
    *spans = next;
}

fn link_line(line: &mut Inline, links: &[Arc<FileLink>]) {
    let taken = line.messages.iter().map(|(words, _)| words.clone());
    line.files = find(&line.text, links, &taken.collect::<Vec<_>>());
    for (words, _) in &line.files {
        look_like_link(&mut line.spans, words);
    }
}

/// Finds the names everywhere but in code blocks.
pub fn link_files(blocks: &mut [Block], links: &[Arc<FileLink>]) {
    if links.is_empty() {
        return;
    }
    for block in blocks {
        match block {
            Block::Text { inline, .. } => link_line(inline, links),
            Block::Quote(children) => link_files(children, links),
            Block::List { items, .. } => {
                for (_, children) in items {
                    link_files(children, links);
                }
            }
            Block::Table(rows) => {
                let cells = rows.iter_mut().flatten();
                cells.for_each(|cell| link_line(cell, links));
            }
            Block::Code { .. } | Block::Rule => {}
        }
    }
}

#[cfg(test)]
#[path = "message_file_links_tests.rs"]
mod tests;
