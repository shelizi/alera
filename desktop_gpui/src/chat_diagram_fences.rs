//! Which Mermaid blocks of a message are drawn: finished ones, and not more
//! than a message is allowed. The others keep a mark behind their language and
//! stay text.
use crate::management_markdown::Block;
use crate::markdown_references::is_diagram_fence;

const MAX_PER_MESSAGE: usize = 8;

/// The language to keep for the fenced block that `source` holds.
pub(crate) fn fence_language(language: &str, source: Option<&str>) -> String {
    let writing = is_diagram_fence(language) && !source.is_some_and(is_closed);
    if writing {
        left_as_text(language)
    } else {
        language.to_owned()
    }
}

fn left_as_text(language: &str) -> String {
    format!("{language} …")
}

/// Whether the last line ends the fence that the first one began.
fn is_closed(fenced: &str) -> bool {
    let mut lines = fenced.trim_end().lines();
    let marker = lines
        .next()
        .and_then(|line| line.trim_start().chars().next());
    let Some(marker) = marker.filter(|marker| matches!(marker, '`' | '~')) else {
        return false;
    };
    lines.next_back().is_some_and(|line| {
        // A fence inside a quote repeats its mark on every line.
        let line = line.trim_start_matches([' ', '\t', '>']);
        line.len() >= 3 && line.chars().all(|character| character == marker)
    })
}

pub(crate) fn limit_diagrams(blocks: &mut [Block], found: &mut usize) {
    for block in blocks {
        match block {
            Block::Code { language, .. } if is_diagram_fence(language) => {
                *found += 1;
                if *found > MAX_PER_MESSAGE {
                    *language = left_as_text(language);
                }
            }
            Block::Quote(children) => limit_diagrams(children, found),
            Block::List { items, .. } => {
                for (_, children) in items {
                    limit_diagrams(children, found);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::management_markdown::parse_unhighlighted;

    fn languages(source: &str) -> Vec<String> {
        parse_unhighlighted(source)
            .into_iter()
            .filter_map(|block| match block {
                Block::Code { language, .. } => Some(language),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_finished_diagrams_are_drawn() {
        assert_eq!(languages("```mermaid\nflowchart TD\n```"), ["mermaid"]);
        assert_eq!(languages("~~~~mmd\nflowchart TD\n~~~~\n"), ["mmd"]);
        assert_eq!(languages("```mermaid\nflowchart TD"), ["mermaid …"]);
        assert_eq!(languages("```mermaid"), ["mermaid …"]);
        assert_eq!(languages("```rust\nfn main() {}"), ["rust"]);
        assert!(is_closed("```mermaid\n> flowchart TD\n> ```"));
    }

    #[test]
    fn a_message_draws_eight_diagrams() {
        let source = "```mermaid\nflowchart TD\n```\n\n".repeat(10);
        let drawn = languages(&source);
        assert_eq!(
            drawn
                .iter()
                .filter(|language| *language == "mermaid")
                .count(),
            8
        );
        assert_eq!(drawn.len(), 10);
    }
}
