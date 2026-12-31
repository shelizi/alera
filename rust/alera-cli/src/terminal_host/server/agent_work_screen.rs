//! Recognizes the screen of an Agent that is in the middle of a turn. Claude
//! Code and Codex both name the key that stops them, and only while they work,
//! also while they shorten their conversation.
//!
//! Only the place where the program itself draws those words counts, because an
//! Agent can also write them in an answer. The rest of the screen may have been
//! drawn too long ago to be known, so a row that is missing proves nothing.
use regex::Regex;
use std::sync::LazyLock;

use super::first_agent_message::{incomplete_paint, is_rule};

/// Enough for the parts that are drawn again and again while an Agent works.
pub(super) const SCREEN_BYTES: usize = 256 * 1024;
const MAX_CELLS: usize = 128 * 1024;
const STOP_KEY: &str = "esc to interrupt";
/// What Codex shows between its status and the input for messages it holds.
const HELD_BY_CODEX: &[&str] = &["• Messages to be submitted", "• Queued follow-up"];

pub(super) fn can_be_recognized(agent: &str) -> bool {
    matches!(agent, "claude" | "codex")
}

/// False also means that it cannot be told.
pub(super) fn shows_work(agent: &str, raw: &[u8], (cols, rows): (u16, u16)) -> bool {
    if !can_be_recognized(agent)
        || cols == 0
        || rows == 0
        || usize::from(cols) * usize::from(rows) > MAX_CELLS
        || incomplete_paint(&String::from_utf8_lossy(raw))
    {
        return false;
    }
    let mut terminal = vt100::Parser::new(rows, cols, 0);
    terminal.process(raw);
    let lines: Vec<String> = terminal
        .screen()
        .rows(0, cols)
        .map(|line| line.trim_end().to_owned())
        .collect();
    match agent {
        "claude" => claude_works(&lines),
        _ => codex_works(&lines),
    }
}

/// The last row of Claude Code is its own, below the input. A question takes
/// the place of both.
fn claude_works(lines: &[String]) -> bool {
    let Some(last) = lines.iter().rposition(|line| !line.is_empty()) else {
        return false;
    };
    let below_input = last
        .checked_sub(1)
        .is_some_and(|above| lines[above].is_empty() || is_rule(&lines[above]));
    below_input && lines[last].split(" · ").any(|part| part.trim() == STOP_KEY)
}

/// Such as `◦ Compacting context (29s • esc to interrupt)`. Codex removes the
/// row at the end of the turn, and shows a question instead of it.
fn codex_works(lines: &[String]) -> bool {
    static STATUS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[•◦] \S.* \((?:\d+h )?(?:\d+m )?\d+s • esc to interrupt\)(?: · .*)?$")
            .unwrap()
    });
    static CHOICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*› \d+\. ").unwrap());
    let Some(status) = lines.iter().rposition(|line| STATUS.is_match(line)) else {
        return false;
    };
    lines[status + 1..].iter().all(|line| {
        let own = line.is_empty()
            || line.starts_with([' ', '›'])
            || HELD_BY_CODEX.iter().any(|held| line.starts_with(held));
        own && !CHOICE.is_match(line)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(lines: &[&str]) -> Vec<u8> {
        format!("\x1b[2J\x1b[H{}", lines.join("\r\n")).into_bytes()
    }

    fn works(agent: &str, lines: &[&str]) -> bool {
        shows_work(agent, &screen(lines), (80, 24))
    }

    const CODEX_INPUT: &[&str] = &[
        "",
        "                                                 ⚠ 5h limit: 45% left · /status",
        "",
        "› Ask Codex to do anything",
        "",
        "  ← for agents · ? for shortcuts",
    ];

    fn codex(above: &[&str]) -> bool {
        works("codex", &[above, CODEX_INPUT].concat())
    }

    #[test]
    fn codex_works_as_long_as_it_shows_its_status() {
        for status in [
            "• Working (3s • esc to interrupt)",
            "◦ Checking duplicate utility methods (4m 34s • esc to interrupt)",
            "• Working (1h 2m 3s • esc to interrupt) · Running hook",
        ] {
            assert!(codex(&["• I look at it.", "", status]), "{status}");
        }
        assert!(codex(&[
            "◦ Compacting context (29s • esc to interrupt)",
            "  └ Making room to continue.",
        ]));
        assert!(codex(&[
            "• Working (9s • esc to interrupt)",
            "",
            "• Messages to be submitted after next tool call",
            "  ↳ Go on",
        ]));
        // The input was drawn too long ago.
        assert!(works(
            "codex",
            &["◦ Compacting context (7s • esc to interrupt)"]
        ));
    }

    #[test]
    fn words_about_a_status_are_none() {
        assert!(!codex(&["• Done."]));
        assert!(!codex(&[
            "• It showed \"Compacting context (29s • esc to interrupt)\" then."
        ]));
        assert!(!codex(&["  • Working (3s • esc to interrupt)"]));
        // More was said since.
        assert!(!codex(&[
            "• Working (3s • esc to interrupt)",
            "",
            "• Done."
        ]));
        assert!(!works(
            "codex",
            &[
                "• Working (3s • esc to interrupt)",
                "",
                "  Would you like to run this command?",
                "› 1. Yes, proceed",
                "  2. No",
            ]
        ));
        let rule = "─".repeat(80);
        let quoted = [
            "● The footer is: auto mode on · esc to interrupt",
            "",
            &rule,
            "❯ why · esc to interrupt",
            &rule,
            "  ⏵⏵ auto mode on (shift+tab to cycle) · ← for agents",
        ];
        assert!(!works("claude", &quoted));
        assert!(!works("claude", &["❯ why · esc to interrupt"]));
        assert!(!works("grok", &["• Working (3s • esc to interrupt)"]));
    }

    #[test]
    fn claude_works_as_long_as_its_last_row_names_the_key() {
        let rule = "─".repeat(80);
        for status in ["✽ Compacting conversation… (4s)", "✶ Mulling… (47s)"] {
            for below in [rule.as_str(), ""] {
                for footer in [
                    "  ⏵⏵ auto mode on (shift+tab to cycle) · esc to interrupt",
                    "  ⏵⏵ auto mode on (shift+tab to cycle) · esc to interrupt · ← for agents",
                    "  esc to interrupt",
                ] {
                    let lines = [status, "", &rule, "❯", below, footer];
                    assert!(works("claude", &lines), "{status} {footer}");
                }
            }
        }
    }

    #[test]
    fn only_the_present_and_complete_screen_counts() {
        let working = screen(&["◦ Compacting context (29s • esc to interrupt)"]);
        let with = |more: &str| [&working[..], more.as_bytes()].concat();
        assert!(shows_work("codex", &working, (80, 24)));
        assert!(!shows_work("codex", &with("\x1b[1;1H\x1b[2K"), (80, 24)));
        assert!(!shows_work("codex", &with("\x1b[?2026h"), (80, 24)));
        assert!(!shows_work("codex", &working, (0, 24)));
        // The oldest bytes may begin in the middle of a character.
        let cut = [&"─".as_bytes()[1..], &working[..]].concat();
        assert!(shows_work("codex", &cut, (80, 24)));
    }
}
