//! Advanced in-document Find/Replace. The literal fast path is shared with
//! Git comparison; advanced matching is opt-in and never edits disk.
use super::*;
use crate::project_search::ContentSearchOptions;
use regex::{Captures, Regex};

pub struct EditorFindPattern {
    literal: EditorSearch,
    regex: Option<Regex>,
    expand_captures: bool,
}

impl EditorFindPattern {
    pub fn new(query: &str, options: ContentSearchOptions) -> io::Result<Self> {
        let regex = if options.regex || options.whole_word {
            options.matcher(query)?
        } else {
            None
        };
        Ok(Self {
            literal: EditorSearch::new(query, options.case_sensitive),
            regex,
            expand_captures: options.regex,
        })
    }

    /// Preserve whole graphemes, including CRLF, in advanced mode too.
    /// As in workspace replacement, ignore zero-width matches rather than
    /// allowing repeated navigation to the same empty selection.
    pub fn matches_text(&self, text: &str) -> Vec<Range<usize>> {
        let Some(regex) = &self.regex else {
            return self.literal.matches_text(text);
        };
        let boundaries: Vec<_> = text
            .grapheme_indices(true)
            .map(|(offset, _)| offset)
            .chain(std::iter::once(text.len()))
            .collect();
        regex
            .find_iter(text)
            .filter(|m| {
                !m.is_empty()
                    && boundaries.binary_search(&m.start()).is_ok()
                    && boundaries.binary_search(&m.end()).is_ok()
            })
            .map(|m| m.range())
            .collect()
    }

    pub fn find_next(&self, doc: &mut EditorDocument) -> io::Result<Option<Range<usize>>> {
        self.navigate(doc, false)
    }

    pub fn find_previous(&self, doc: &mut EditorDocument) -> io::Result<Option<Range<usize>>> {
        self.navigate(doc, true)
    }

    fn navigate(
        &self,
        doc: &mut EditorDocument,
        previous: bool,
    ) -> io::Result<Option<Range<usize>>> {
        ensure_not_composing(doc)?;
        let matches = self.matches_text(doc.content());
        let selection = doc.selection();
        let found = if previous {
            matches
                .iter()
                .rev()
                .find(|range| range.end <= selection.start)
                .or_else(|| matches.last())
        } else {
            matches
                .iter()
                .find(|range| range.start >= selection.end)
                .or_else(|| matches.first())
        }
        .cloned();
        if let Some(range) = &found {
            doc.set_selection(range.clone())?;
        }
        Ok(found)
    }

    fn expand_for_match(
        &self,
        text: &str,
        range: &Range<usize>,
        replacement: &str,
        budget: usize,
    ) -> io::Result<String> {
        if !self.expand_captures {
            if replacement.len() > budget {
                return Err(replacement_limit());
            }
            return Ok(replacement.to_owned());
        }
        let regex = self
            .regex
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing regex"))?;
        let captures = regex
            .captures_at(text, range.start)
            .filter(|caps| caps.get(0).is_some_and(|m| m.range() == *range))
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "Search match no longer exists")
            })?;
        bounded_expansion(regex, &captures, replacement, budget)
    }

    pub fn replace_current(&self, doc: &mut EditorDocument, replacement: &str) -> io::Result<bool> {
        ensure_not_composing(doc)?;
        let range = doc.selection();
        if !self.matches_text(doc.content()).contains(&range) {
            return Ok(false);
        }
        let budget = MAX_EDITOR_BYTES - (doc.content().len() - range.len());
        let expanded = self.expand_for_match(doc.content(), &range, replacement, budget)?;
        let selection =
            byte_to_utf16(doc.content(), range.start)..byte_to_utf16(doc.content(), range.end);
        doc.replace(Some(selection), &expanded)?;
        Ok(true)
    }

    pub fn replace_all(&self, doc: &mut EditorDocument, replacement: &str) -> io::Result<usize> {
        ensure_not_composing(doc)?;
        if self.regex.is_none() {
            return self.literal.replace_all(doc, replacement);
        }
        let text = doc.content();
        let matches = self.matches_text(text);
        if matches.is_empty() {
            return Ok(0);
        }
        let retained = text.len() - matches.iter().map(|range| range.len()).sum::<usize>();
        let mut remaining = MAX_EDITOR_BYTES - retained;
        let mut result = String::with_capacity(text.len());
        let mut cursor = 0;
        for range in &matches {
            let expanded = self.expand_for_match(text, range, replacement, remaining)?;
            remaining -= expanded.len();
            result.push_str(&text[cursor..range.start]);
            result.push_str(&expanded);
            cursor = range.end;
        }
        result.push_str(&text[cursor..]);
        let end = byte_to_utf16(text, text.len());
        // Validate and apply only after every expansion fits. One Undo step.
        doc.replace(Some(0..end), &result)?;
        Ok(matches.len())
    }
}

fn replacement_limit() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Expanded replacement exceeds editor size limit",
    )
}

/// Bound capture expansion before allocating repeated group contents.
fn bounded_expansion(
    regex: &Regex,
    captures: &Captures<'_>,
    template: &str,
    budget: usize,
) -> io::Result<String> {
    if template.len() > MAX_EDITOR_BYTES {
        return Err(replacement_limit());
    }
    let mut result = String::new();
    let mut overflow = false;
    regex_automata::util::interpolate::string(
        template,
        |index, output| {
            if let Some(group) = captures.get(index) {
                if overflow || output.len().saturating_add(group.len()) > budget {
                    overflow = true;
                } else {
                    output.push_str(group.as_str());
                }
            }
        },
        |name| regex.capture_names().position(|item| item == Some(name)),
        &mut result,
    );
    if overflow || result.len() > budget {
        Err(replacement_limit())
    } else {
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(regex: bool, whole_word: bool, case_sensitive: bool) -> ContentSearchOptions {
        ContentSearchOptions {
            regex,
            whole_word,
            case_sensitive,
        }
    }

    #[test]
    fn advanced_find_whole_words_and_case() {
        let text = "Cat cat scatter cat_1 cat-2 CAT";
        let search = EditorFindPattern::new("cat", options(false, true, false)).unwrap();
        assert_eq!(
            search
                .matches_text(text)
                .iter()
                .map(|r| &text[r.clone()])
                .collect::<Vec<_>>(),
            ["Cat", "cat", "cat", "CAT"]
        );
        let search = EditorFindPattern::new("cat", options(false, true, true)).unwrap();
        assert_eq!(search.matches_text(text).len(), 2);
    }

    #[test]
    fn advanced_find_capture_replace_is_atomic_and_preserves_crlf() {
        let root = tempfile::tempdir().unwrap();
        let mut doc = EditorDocument::scratch(root.path()).unwrap();
        let original = "item=12\r\nitem=34\r\nitem=中文";
        doc.replace(None, original).unwrap();
        let history = doc.history_depth();
        let search =
            EditorFindPattern::new(r"item=(?P<value>\d+)", options(true, false, true)).unwrap();
        assert_eq!(search.replace_all(&mut doc, "value:${value}").unwrap(), 2);
        assert_eq!(doc.content(), "value:12\r\nvalue:34\r\nitem=中文");
        assert_eq!(doc.history_depth().0, history.0 + 1);
        assert!(doc.undo());
        assert_eq!(doc.content(), original);
        doc.set_selection(0..0).unwrap();
        assert!(search.find_next(&mut doc).unwrap().is_some());
        assert!(search.replace_current(&mut doc, "$1").unwrap());
        assert_eq!(doc.content(), "12\r\nitem=34\r\nitem=中文");
    }

    #[test]
    fn advanced_find_rejects_invalid_zero_width_and_grapheme_splits() {
        assert!(EditorFindPattern::new("(", options(true, false, true)).is_err());
        let text = "e\u{301} 🧑‍💻\r\n中";
        for query in ["e", "💻", r"\n", "^", r"\b"] {
            let search = EditorFindPattern::new(query, options(true, false, true)).unwrap();
            assert!(search.matches_text(text).is_empty(), "{query}");
        }
        let search = EditorFindPattern::new(r"\r\n|中", options(true, false, true)).unwrap();
        assert_eq!(
            search
                .matches_text(text)
                .iter()
                .map(|r| &text[r.clone()])
                .collect::<Vec<_>>(),
            ["\r\n", "中"]
        );
    }

    #[test]
    fn advanced_find_expansion_limit_preserves_document_and_history() {
        let root = tempfile::tempdir().unwrap();
        let mut doc = EditorDocument::scratch(root.path()).unwrap();
        let original = "a".repeat(MAX_EDITOR_BYTES / 4);
        doc.replace(None, &original).unwrap();
        let selection = doc.selection();
        let history = doc.history_depth();
        let search = EditorFindPattern::new("(a+)", options(true, false, true)).unwrap();
        assert!(search.replace_all(&mut doc, "$1$1$1$1$1").is_err());
        assert_eq!(doc.content(), original);
        assert_eq!(doc.selection(), selection);
        assert_eq!(doc.history_depth(), history);
    }
}
