//! Reads the question of an Agent program whether its folder may be trusted.
//!
//! Only a screen that ends with one of the known questions, word for word, is
//! recognized. The task of the Agent is often still above it and may contain
//! any of these words, so nothing above the question counts, and anything that
//! is added to it makes it an unknown screen. Each layout comes from a recorded
//! screen in `first_message_samples`. Do not add one from memory.

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FolderTrustPrompt {
    pub(super) agent: &'static str,
    /// As the program shows it, joined again when it was wrapped.
    pub(super) folder: String,
    pub(super) trust_selected: bool,
    /// The key that goes from the other option to the one that trusts.
    pub(super) key_to_trust: &'static str,
}

enum Part {
    Text(&'static str),
    Folder,
}

struct Layout {
    agent: &'static str,
    parts: &'static [Part],
    selection: char,
    trust: &'static str,
    refuse: &'static str,
    footer: &'static str,
    /// The program shows its mode and model below the question.
    status_below: bool,
}

const LAYOUTS: &[Layout] = &[
    Layout {
        agent: "devin",
        parts: &[
            Part::Text("Do you trust the authors of this directory?"),
            Part::Text(
                "For security, devin.exe should not be run in directories with untrusted content.",
            ),
            Part::Folder,
        ],
        selection: '┃',
        trust: "1 Yes, trust",
        refuse: "2 No, exit",
        footer: "↑↓ select · ↵ confirm · esc cancel",
        status_below: false,
    },
    Layout {
        agent: "claude",
        parts: &[
            Part::Text("Trust this folder?"),
            Part::Folder,
            Part::Text("Files here can run code without asking."),
            Part::Text("Learn more: https://code.claude.com/docs/en/permissions"),
        ],
        selection: '❯',
        trust: "Yes, I trust this folder",
        refuse: "No, exit",
        footer: "enter to confirm · esc to cancel",
        status_below: false,
    },
    Layout {
        agent: "agy",
        parts: &[
            Part::Text("Accessing workspace:"),
            Part::Folder,
            Part::Text("Do you trust the contents of this project?"),
            Part::Text(
                "Antigravity CLI requires permission to read, edit, and execute files here.",
            ),
        ],
        selection: '>',
        trust: "Yes, I trust this folder",
        refuse: "No, exit",
        footer: "↑/↓ Navigate · enter Confirm",
        status_below: true,
    },
];

/// Whether the question of this Agent is known.
pub(super) fn asks_in_a_known_way(agent: &str) -> bool {
    LAYOUTS.iter().any(|layout| layout.agent == agent)
}

/// The question the screen ends with.
pub(super) fn folder_trust_prompt(screen: &[String]) -> Option<FolderTrustPrompt> {
    let rows: Vec<&str> = screen
        .iter()
        .map(|row| row.trim())
        .filter(|row| !row.is_empty())
        .collect();
    LAYOUTS.iter().find_map(|layout| layout.read(&rows))
}

impl Layout {
    fn read(&self, rows: &[&str]) -> Option<FolderTrustPrompt> {
        let (last, above) = rows.split_last()?;
        let rows = if self.status_below && is_status(last) {
            above
        } else {
            rows
        };
        let (footer, rows) = rows.split_last()?;
        if *footer != self.footer {
            return None;
        }
        let (rows, [first, second]) = rows.split_last_chunk::<2>()?;
        let (first, second) = (self.option(first)?, self.option(second)?);
        if first.trusts == second.trusts || first.selected == second.selected {
            return None;
        }
        // The lowest place it can begin, because the text above may quote it.
        let folder = (0..rows.len())
            .rev()
            .find_map(|start| self.folder(&rows[start..]))?;
        let trust_is_first = first.trusts;
        Some(FolderTrustPrompt {
            agent: self.agent,
            folder,
            trust_selected: first.selected == trust_is_first,
            key_to_trust: if trust_is_first { "Up" } else { "Down" },
        })
    }

    fn option(&self, row: &str) -> Option<ShownOption> {
        let marked = row.strip_prefix(self.selection);
        let label = marked.unwrap_or(row).trim_start();
        let trusts = label == self.trust;
        (trusts || label == self.refuse).then_some(ShownOption {
            trusts,
            selected: marked.is_some(),
        })
    }

    /// Every row must belong to the question.
    fn folder(&self, rows: &[&str]) -> Option<String> {
        let mut rows = rows;
        let mut folder = String::new();
        for (at, part) in self.parts.iter().enumerate() {
            match part {
                Part::Text(text) => rows = after_text(rows, text)?,
                Part::Folder => {
                    let end = match self.parts.get(at + 1) {
                        Some(Part::Text(next)) => (1..rows.len())
                            .find(|start| after_text(&rows[*start..], next).is_some())?,
                        _ => rows.len(),
                    };
                    folder = rows[..end].concat();
                    rows = &rows[end..];
                }
            }
        }
        (rows.is_empty() && !folder.is_empty()).then_some(folder)
    }
}

struct ShownOption {
    trusts: bool,
    selected: bool,
}

/// The rows below `text`, which may be wrapped between words.
fn after_text<'a, 'b>(rows: &'a [&'b str], text: &str) -> Option<&'a [&'b str]> {
    let mut read = String::new();
    for (at, row) in rows.iter().enumerate() {
        if at == 0 {
            // Devin draws this sign before its question.
            read.push_str(row.strip_prefix('✱').unwrap_or(row).trim_start());
        } else {
            read.push(' ');
            read.push_str(row);
        }
        if read == text {
            return Some(&rows[at + 1..]);
        }
        if !text.starts_with(read.as_str()) {
            return None;
        }
    }
    None
}

/// `accept-edits` or `accept-edits · Gemini Helium · xhigh`, and no sentence.
fn is_status(row: &str) -> bool {
    row.split(" · ").count() <= 3
        && (row.contains(" · ") || !row.contains(' '))
        && row
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || " ·.-()".contains(ch))
}

#[cfg(test)]
#[path = "folder_trust_prompt_tests.rs"]
mod tests;
