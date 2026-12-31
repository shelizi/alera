//! What an answer says about the messages it links to: whether they wait for
//! the user, and what they are when the link itself does not tell.
use crate::management_markdown::{Block, Inline, InlineStyle};
use crate::message_file_links::FileLink;
use std::{ops::Range, sync::Arc};

/// What a message waits for that another one refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CitationState {
    /// A question without an answer.
    Asks,
    /// Finished work of the user that nobody checks yet.
    Reported,
    /// Finished work that its Bot checks. The user has nothing to do.
    Checking,
    /// It is not stored any more.
    Gone,
}

impl CitationState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Asks => "Waiting for Your Answer",
            Self::Reported => "Not Checked Yet",
            Self::Checking => "Waiting for the Lead to Check",
            Self::Gone => "No Longer There",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Citation {
    pub id: String,
    pub state: Option<CitationState>,
    /// Who wrote it, and how it begins.
    pub said: String,
}

/// How a piece of a line looks that is not plain text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CitedStyle {
    pub inline: InlineStyle,
    /// Words that open a message.
    pub cites: bool,
    pub state: Option<CitationState>,
}

/// A line as it is drawn, with the state after each link.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CitedLine {
    pub text: String,
    pub spans: Vec<(Range<usize>, CitedStyle)>,
    pub links: Vec<(Range<usize>, String)>,
    pub files: Vec<(Range<usize>, Arc<FileLink>)>,
    pub web_links: Vec<(Range<usize>, String)>,
}

/// Tells every link what is known about its message.
pub fn cite(blocks: &mut [Block], citations: &[Citation]) {
    let tell = |line: &mut Inline| {
        for (_, id) in &line.messages {
            let known = citations.iter().find(|known| known.id == *id);
            line.cited.extend(known.cloned());
        }
    };
    if citations.is_empty() {
        return;
    }
    for block in blocks {
        match block {
            Block::Text { inline, .. } => tell(inline),
            Block::Quote(children) => cite(children, citations),
            Block::List { items, .. } => {
                for (_, children) in items {
                    cite(children, citations);
                }
            }
            Block::Table(rows) => rows.iter_mut().flatten().for_each(tell),
            Block::Code { .. } | Block::Rule => {}
        }
    }
}

/// `say` translates the state of a message and the name of one without words.
pub fn cited_line(line: &Inline, say: impl Fn(&str) -> String) -> CitedLine {
    let mut out = CitedLine::default();
    let mut at = 0;
    for (words, id) in &line.messages {
        // A link inside of another one is none.
        if words.start < at {
            continue;
        }
        take(line, at..words.start, None, &mut out);
        let known = line.cited.iter().find(|known| known.id == *id);
        let state = known.and_then(|known| known.state);
        let start = out.text.len();
        if line.text[words.clone()].trim().is_empty() {
            let said = known.map(|known| known.said.as_str()).unwrap_or_default();
            out.text.push_str(&match said {
                "" => say("Message"),
                said => said.to_owned(),
            });
            let inline = InlineStyle {
                link: true,
                ..Default::default()
            };
            let style = CitedStyle {
                inline,
                cites: true,
                state,
            };
            out.spans.push((start..out.text.len(), style));
        } else {
            take(line, words.clone(), Some(state), &mut out);
        }
        if let Some(state) = state {
            let from = out.text.len();
            out.text.push_str(&format!(" ({})", say(state.label())));
            let style = CitedStyle {
                state: Some(state),
                ..Default::default()
            };
            out.spans.push((from..out.text.len(), style));
        }
        out.links.push((start..out.text.len(), id.clone()));
        at = words.end;
    }
    take(line, at..line.text.len(), None, &mut out);
    out
}

/// Copies a part of a line. `cites` holds the state of the message when these
/// are the words of a link.
fn take(
    line: &Inline,
    part: Range<usize>,
    cites: Option<Option<CitationState>>,
    out: &mut CitedLine,
) {
    let to = out.text.len();
    out.text.push_str(&line.text[part.clone()]);
    for (words, file) in &line.files {
        if part.start <= words.start && words.end <= part.end {
            let words = words.start - part.start + to..words.end - part.start + to;
            out.files.push((words, file.clone()));
        }
    }
    for (words, url) in &line.web_links {
        if part.start <= words.start && words.end <= part.end {
            let words = words.start - part.start + to..words.end - part.start + to;
            out.web_links.push((words, url.clone()));
        }
    }
    for (span, inline) in &line.spans {
        let (start, end) = (span.start.max(part.start), span.end.min(part.end));
        if start < end {
            let style = CitedStyle {
                inline: *inline,
                cites: cites.is_some(),
                state: cites.flatten(),
            };
            out.spans
                .push((start - part.start + to..end - part.start + to, style));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::management_markdown::parse;

    #[test]
    fn management_citations_name_what_waits() {
        let source = "- I need [the **database**](alera-message:a), [](alera-message:b) and [old](alera-message:c) *now*.";
        let known = |id: &str, state, said: &str| Citation {
            id: id.into(),
            state,
            said: said.into(),
        };
        let mut blocks = parse(source);
        cite(
            &mut blocks,
            &[
                known("a", Some(CitationState::Asks), "Scout: Which one?"),
                known("b", None, "Codex: Fixed"),
                known("c", Some(CitationState::Gone), ""),
            ],
        );
        let Block::List { items, .. } = &blocks[0] else {
            panic!("no list");
        };
        let Block::Text { inline, .. } = &items[0].1[0] else {
            panic!("no text");
        };
        let line = cited_line(inline, str::to_uppercase);
        assert_eq!(
            line.text,
            "I need the database (WAITING FOR YOUR ANSWER), Codex: Fixed and old (NO LONGER THERE) now."
        );
        let words = line.links.iter().map(|(at, id)| (&line.text[at.clone()], id.as_str()));
        assert_eq!(
            words.collect::<Vec<_>>(),
            [
                ("the database (WAITING FOR YOUR ANSWER)", "a"),
                ("Codex: Fixed", "b"),
                ("old (NO LONGER THERE)", "c")
            ]
        );
        // No two looks for the same words.
        assert!(line.spans.windows(2).all(|two| two[0].0.end <= two[1].0.start));
        let last = line.spans.last().unwrap();
        assert!(last.1.inline.italic && &line.text[last.0.clone()] == "now");
    }

    #[test]
    fn management_citations_of_an_older_host_say_nothing() {
        let blocks = parse("See [this](alera-message:a).");
        let Block::Text { inline, .. } = &blocks[0] else {
            panic!("no text");
        };
        assert_eq!(cited_line(inline, str::to_owned).text, "See this.");
    }

    #[test]
    fn management_citations_keep_external_web_link_ranges() {
        let blocks = parse("See [the report](alera-message:a) and [docs](https://example.test).");
        let Block::Text { inline, .. } = &blocks[0] else {
            panic!("no text");
        };
        let line = cited_line(inline, str::to_owned);
        let (range, url) = &line.web_links[0];
        assert_eq!(&line.text[range.clone()], "docs");
        assert_eq!(url, "https://example.test");
    }
}
