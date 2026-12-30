//! A fresh launch is eligible for one message, never for global Agent control.
use crate::terminal_host::session::Session;
use alera_core::agent_descriptor::canonical_agent_id;
use regex::Regex;
use std::sync::LazyLock;

const UNKNOWN: &str = "Cannot verify an idle Agent prompt. Check the Terminal for a question or sign-in. Nothing was sent.";
const REVIEW: &str = "Codex is waiting for the user to review Hooks. Nothing was sent.";
const TRUST: &str =
    "The Agent is waiting for the user to trust this project or folder. Nothing was sent.";
const LOGIN: &str = "The Agent is waiting for the user to sign in. Nothing was sent.";
pub(super) const QUOTA_MENU: &str = "The Agent is stopped at a quota menu. Close the menu in its Terminal; Alera never chooses upgrade or model options.";
const CONFIRM: &str =
    "The Agent is waiting for user confirmation in its Terminal. Nothing was sent.";

impl Session {
    pub(super) fn unreported_agent(&self) -> Option<&'static str> {
        let agent = canonical_agent_id(self.agent_identity.declared.as_deref()?)?;
        if !self.running() {
            return None;
        }
        let restored =
            self.recovered || self.agent_identity.resumed.is_some() || self.agent_identity.unheard;
        if restored {
            // Never treat a shell or unverified child process as a restored Agent.
            return (self.agent_identity.detected == Some(agent)).then_some(agent);
        }
        self.agent_identity.first_message_start?;
        self.agent_identity
            .detected
            .is_none_or(|seen| seen == agent)
            .then_some(agent)
    }

    pub(super) fn recent_screen_tail(&self, start: Option<u64>) -> Result<String, &'static str> {
        let (oldest, end) = self.output_stream_range();
        let size = match start {
            Some(start) => end.saturating_sub(start),
            None => end.saturating_sub(oldest),
        }
        .min(65536) as usize;
        // Do not use line-aligned tail snapshots here: skipping to the next
        // newline can drop row 1 of a fresh screen redraw (such as a trust prompt).
        let output = self.exact_tail_bytes(size);
        let slice = if start.is_none() && size == 65536 {
            // A 64 KiB cap can cut the first UTF-8 codepoint of an older capture.
            let skip = output
                .iter()
                .take(3)
                .take_while(|byte| (**byte & 0xC0) == 0x80)
                .count();
            &output[skip..]
        } else {
            &output[..]
        };
        std::str::from_utf8(slice).map(str::to_owned).map_err(|_| UNKNOWN)
    }

    pub(super) fn first_message_provider(&self) -> Result<&'static str, &'static str> {
        let agent = self.unreported_agent().ok_or("No Agent has reported from this Terminal and no fresh Agent launch is available. Nothing was sent.")?;
        if self.agent_identity.first_message_sent {
            return Err("The first message was already submitted. Wait for the Agent to report.");
        }
        let (oldest, end) = self.output_stream_range();
        let start = self.agent_identity.first_message_start;
        let raw = self.recent_screen_tail(start)?;
        check_prompt(agent, &raw, self.current_dims, true)?;
        if let Some(start) = start {
            let total = end.saturating_sub(start);
            if (start < oldest || total > 65536) && !raw.contains("\x1b[2J") {
                return Err(UNKNOWN);
            }
        }
        if self.agent_identity.detected != Some(agent) {
            return Err("The launched Agent process has not been verified. Nothing was sent.");
        }
        Ok(agent)
    }

    // The paste changes the composer, but an approval arriving before the
    // deferred Enter must still revoke the writer's permit.
    pub(super) fn first_message_blocked(&self) -> bool {
        let Some(start) = self.agent_identity.first_message_start else {
            return false;
        };
        if !self.agent_identity.first_message_sent {
            return false;
        }
        let size = self.output_stream_range().1.saturating_sub(start).min(8192) as usize;
        let tail = self.exact_tail_bytes(size);
        check_prompt(
            "",
            &String::from_utf8_lossy(&tail),
            self.current_dims,
            false,
        )
        .is_err()
    }
}

pub(super) fn is_screen_blocker(reason: &str) -> bool {
    matches!(reason, REVIEW | TRUST | LOGIN | QUOTA_MENU | CONFIRM)
}

pub(super) fn check_idle_prompt(
    agent: &str,
    raw: &str,
    dims: (u16, u16),
) -> Result<(), &'static str> {
    check_prompt(agent, raw, dims, true)
}

pub(super) fn check_prompt_blockers(raw: &str, dims: (u16, u16)) -> Result<(), &'static str> {
    check_prompt("", raw, dims, false)
}

pub(super) const HOOK_REVIEW_PHRASES: &[&str] = &[
    "hooks need review",
    "hooks are new or changed",
    "review hooks",
];
pub(super) const TRUST_PHRASES: &[&str] = &[
    "trust this",
    "trust the contents",
    "trust the authors",
    "trust files",
    "trust the files",
    "folder trust",
];
pub(super) const LOGIN_PHRASES: &[&str] = &[
    "sign in",
    "sign-in",
    "log in",
    "login",
    "authenticate",
    "authentication",
    "api key",
    "authorize",
];
pub(super) const CONFIRM_PHRASES: &[&str] = &[
    "confirm",
    "permission required",
    "grant permission",
    "allow ",
    "do you ",
    "would you ",
    "press enter",
    "yes/no",
    "y/n",
    "accept ",
    "continue?",
    "select an option",
];

fn check_prompt(
    agent: &str,
    raw: &str,
    (cols, rows): (u16, u16),
    require_prompt: bool,
) -> Result<(), &'static str> {
    if cols == 0 || rows == 0 || usize::from(cols) * usize::from(rows) > 128 * 1024 {
        return Err(UNKNOWN);
    }
    let mut terminal = vt100::Parser::new(rows, cols, 0);
    terminal.process(raw.as_bytes());
    let screen = terminal.screen();
    let visible = screen.contents().to_ascii_lowercase();
    let plain = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    let has = |words: &[&str]| words.iter().any(|word| plain.contains(word));
    if has(HOOK_REVIEW_PHRASES) {
        return Err(REVIEW);
    }
    if has(TRUST_PHRASES) {
        return Err(TRUST);
    }
    if has(LOGIN_PHRASES) {
        return Err(LOGIN);
    }
    if super::quota_screen::has_quota_menu(&plain) {
        return Err(QUOTA_MENU);
    }
    let approve_text = if agent == "agy" {
        plain.replace("always-approve", "").replace("auto-approved", "")
    } else {
        plain.replace("always-approve", "")
    };
    if has(CONFIRM_PHRASES) || approve_text.contains("approve") {
        return Err(CONFIRM);
    }

    // OSC status is not a screen cell. A startup block can outlive the
    // dialog in the byte stream. Only a fresh, complete composer redraw
    // after that status can retire it without an explicit ready event.
    // Skip capability queries (`\x1b]7501;?`) so they neither falsely block
    // nor mask an earlier real status update.
    let latest_status = raw.rmatch_indices("\x1b]7501;").find_map(|(pos, marker)| {
        let data = &raw[pos + marker.len()..];
        match data.split_once(['\x07', '\x1b']) {
            Some(("?", _)) => None,
            Some(pair) => Some(Ok(pair)),
            None => Some(Err(())),
        }
    });
    if let Some(latest) = latest_status {
        let Ok((status, rest)) = latest else {
            return Err(UNKNOWN);
        };
        let state = status
            .split([':', ';'])
            .find_map(|part| part.strip_prefix("state="));
        match state {
            Some("blocked" | "waiting") => {
                let redraw = rest.strip_prefix('\\').unwrap_or(rest);
                if agent != "codex"
                    || !status.contains("startup/hooks")
                    || !redrawn_codex_prompt(redraw, cols, rows)
                {
                    return Err(if status.contains("hook") {
                        REVIEW
                    } else {
                        CONFIRM
                    });
                }
            }
            Some("ready" | "idle") => {}
            _ => return Err(UNKNOWN),
        }
    }
    if raw
        .rsplit_once("\x1b[?2004l")
        .is_some_and(|(_, tail)| !tail.contains("\x1b[?2004h"))
        // agy leaves alt-screen (`?1049l`) to draw its main idle composer on
        // the normal buffer while keeping bracketed paste (`?2004h`) enabled.
        || (agent != "agy"
            && raw
                .rsplit_once("\x1b[?1049l")
                .is_some_and(|(_, tail)| !tail.contains("\x1b[?1049h")))
    {
        return Err(UNKNOWN);
    }
    if !require_prompt {
        return Ok(());
    }
    if screen.hide_cursor()
        || incomplete_paint(raw)
        || has(&["esc to interrupt", "esc to cancel", "starting session"])
    {
        return Err(UNKNOWN);
    }
    let question_text = if agent == "claude" {
        plain_without_claude_dim_placeholder(screen, cols)
    } else {
        plain.clone()
    };
    if question_text.replace("? for shortcuts", "").contains('?') {
        return Err(UNKNOWN);
    }
    let ready = match agent {
        "codex" => codex_prompt(screen, cols, &plain),
        "grok" => grok_prompt(screen, &plain),
        "agy" => agy_prompt(screen, cols),
        "claude" => claude_prompt(screen, cols),
        "devin" => devin_prompt(screen, cols),
        "copilot" => copilot_prompt(screen, cols),
        _ => false,
    };
    ready.then_some(()).ok_or(UNKNOWN)
}

fn incomplete_paint(raw: &str) -> bool {
    static PARTIAL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1b(?:\[[0-?]*[ -/]*|\][^\x07\x1b]*)?\z").unwrap());
    PARTIAL.is_match(raw)
        || raw
            .rsplit_once("\x1b[?2026h")
            .is_some_and(|(_, tail)| !tail.contains("\x1b[?2026l"))
}

fn redrawn_codex_prompt(raw: &str, cols: u16, rows: u16) -> bool {
    let mut terminal = vt100::Parser::new(rows, cols, 0);
    terminal.process(raw.as_bytes());
    let screen = terminal.screen();
    let plain = screen
        .contents()
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    codex_prompt(screen, cols, &plain)
}

fn codex_prompt(screen: &vt100::Screen, cols: u16, plain: &str) -> bool {
    static FOOTER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\? for shortcuts(?: ⚠ \d+ warnings? · f2 to view)?$").unwrap()
    });
    let (row, col) = screen.cursor_position();
    col == 2
        && screen
            .rows(0, cols)
            .nth(usize::from(row))
            .is_some_and(|line| {
                line.trim()
                    .eq_ignore_ascii_case("› Ask Codex to do anything")
            })
        && FOOTER.is_match(plain)
}

fn grok_prompt(screen: &vt100::Screen, plain: &str) -> bool {
    // A capture can begin midway through a wrapped row. Match the adjacent
    // box edges across wraps, with no typed text between the prompt and edge.
    static BOX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"┌─+┐ │ > │ └─+ grok \d+\.\d+ \([a-z]+\) · always-approve ─┘ grok build \d+\.\d+\.\d+$").unwrap()
    });
    let (row, col) = screen.cursor_position();
    col == 6 && row.saturating_add(5) == screen.size().0 && BOX.is_match(plain)
}

fn is_rule_row(screen: &vt100::Screen, row: u16, cols: u16) -> bool {
    screen
        .rows(0, cols)
        .nth(usize::from(row))
        .is_some_and(|line| {
            let trimmed = line.trim();
            trimmed.chars().count() >= 20 && trimmed.chars().all(|ch| ch == '─')
        })
}

fn is_muted_placeholder_cell(cell: &vt100::Cell) -> bool {
    cell.dim() || matches!(cell.fgcolor(), vt100::Color::Idx(8 | 238..=248))
}

fn empty_composer_between_rules(
    screen: &vt100::Screen,
    cols: u16,
    glyph: &str,
    allow_placeholder: bool,
) -> Option<(u16, String)> {
    let (row, col) = screen.cursor_position();
    if col != 2 || row == 0 || row.saturating_add(2) >= screen.size().0 {
        return None;
    }
    if !is_rule_row(screen, row - 1, cols) || !is_rule_row(screen, row + 1, cols) {
        return None;
    }
    if screen.cell(row, 0)?.contents() != glyph {
        return None;
    }
    let gap = screen.cell(row, 1)?.contents();
    if !gap.is_empty() && !gap.chars().all(|ch| ch.is_whitespace() || ch == '\u{a0}') {
        return None;
    }
    for c in 2..cols {
        let Some(cell) = screen.cell(row, c) else {
            continue;
        };
        let text = cell.contents();
        if text.is_empty() || text.chars().all(|ch| ch.is_whitespace() || ch == '\u{a0}') {
            continue;
        }
        if !allow_placeholder || !is_muted_placeholder_cell(cell) {
            return None;
        }
    }
    let footer = screen
        .rows(0, cols)
        .nth(usize::from(row + 2))?
        .trim()
        .to_ascii_lowercase();
    Some((row, footer))
}

// Claude rotates dimmed placeholder prompts that can end with `?`
// (for example: Try "how do I log an error?"). Ignore `?` only inside
// the verified dimmed composer row, never anywhere else on screen.
fn plain_without_claude_dim_placeholder(screen: &vt100::Screen, cols: u16) -> String {
    let Some((composer_row, _)) = empty_composer_between_rules(screen, cols, "❯", true) else {
        return screen
            .contents()
            .to_ascii_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
    };
    let rows = screen.size().0;
    (0..rows)
        .filter(|&row| row != composer_row)
        .filter_map(|row| screen.rows(0, cols).nth(usize::from(row)))
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn agy_prompt(screen: &vt100::Screen, cols: u16) -> bool {
    empty_composer_between_rules(screen, cols, ">", true)
        .is_some_and(|(_, footer)| footer.starts_with("? for shortcuts") && footer.contains(" · "))
}

fn claude_prompt(screen: &vt100::Screen, cols: u16) -> bool {
    empty_composer_between_rules(screen, cols, "❯", true).is_some_and(|(_, footer)| {
        footer.contains("shift+tab to cycle") || footer.contains("for agents")
    })
}

fn devin_prompt(screen: &vt100::Screen, cols: u16) -> bool {
    empty_composer_between_rules(screen, cols, "❭", true)
        .is_some_and(|(_, footer)| !footer.contains("starting session") && footer.contains(" · "))
}

fn copilot_prompt(screen: &vt100::Screen, cols: u16) -> bool {
    empty_composer_between_rules(screen, cols, "❯", false).is_some_and(|(_, footer)| {
        !footer.contains("loading:")
            && (footer.contains("open sidebar") || footer.contains("/ commands"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REVIEW_SCREEN: &str = include_str!("first_message_samples/codex-1.ansi");
    const IDLE: &str = include_str!("first_message_samples/codex-3.ansi");

    #[test]
    fn first_message_replays_partial_redraw_after_hook_review() {
        let check = |raw: &str| check_prompt("codex", raw, (80, 24), true);
        assert_eq!(check(REVIEW_SCREEN), Err(REVIEW));
        assert_eq!(
            check(REVIEW_SCREEN.split_once("\x1b]7501;").unwrap().0),
            Err(REVIEW)
        );
        let after = format!("{REVIEW_SCREEN}{IDLE}");
        assert!(!after.contains("\x1b[2J"));
        assert_eq!(check(&after), Ok(()));
        assert_eq!(
            check(&format!(
                "{after}\x1b]7501;state=blocked:kind=permission\x07"
            )),
            Err(CONFIRM)
        );
    }

    #[test]
    fn first_message_refuses_unknown_question_with_idle_footer() {
        let raw = format!("{IDLE}\x1b[16;1HChoose an account?\x1b[21;3H");
        assert_eq!(check_prompt("codex", &raw, (80, 24), true), Err(UNKNOWN));
        let grok = include_str!("first_message_samples/grok-1.ansi");
        let moved = format!("{grok}\x1b[1;7H");
        assert_eq!(check_prompt("grok", &moved, (80, 24), true), Err(UNKNOWN));
    }

    #[test]
    fn first_message_requires_a_visible_complete_idle_composer() {
        let check = |raw: &str| check_prompt("codex", raw, (80, 24), true);
        assert_eq!(check(&format!("Sign in\x1b[2J{IDLE}")), Ok(()));
        assert_eq!(check(&format!("{IDLE}\x1b[2J")), Err(UNKNOWN));
        assert_eq!(
            check(&format!("{IDLE}\x1b[21;3Hdraft\x1b[21;3H")),
            Err(UNKNOWN)
        );
        assert_eq!(check(&format!("{IDLE}\x1b[?2026h")), Err(UNKNOWN));
        assert_eq!(
            check(&format!("{IDLE}\x1b[2;3HSign in\x1b[21;3H")),
            Err(LOGIN)
        );
    }

    #[test]
    fn first_message_blocked_reads_row_one_right_after_marker() {
        let mut session = Session::driver_test_stub("s1", 80, 24);
        session.append_output(b"\x1b[2J\x1b[H> Ask Codex to do anything\r\n? for shortcuts\r\n");
        session.agent_identity.first_message_start = Some(session.output_stream_range().1);
        session.agent_identity.first_message_sent = true;
        session.append_output(b"\x1b[2J\x1b[?25l\x1b[HTrust this folder?\x1b[K\r\n\x1b[K\r\n");
        assert!(session.first_message_blocked());
    }

    #[test]
    fn restored_sessions_accept_verified_idle_screen_and_fail_closed() {
        let make = |agent: Option<&str>, detected: Option<&'static str>, mode: &str| {
            let mut session = Session::driver_test_stub("s1", 80, 24);
            session.buffer = crate::terminal_host::buffer::ScrollbackBuffer::new(65536, &[]);
            session.agent_identity.declared = agent.map(str::to_owned);
            session.agent_identity.detected = detected;
            session.agent_identity.first_message_start = None;
            match mode {
                "recovered" => session.recovered = true,
                "resumed" => session.agent_identity.resumed = agent.and_then(canonical_agent_id),
                "unheard" => session.agent_identity.unheard = true,
                _ => {}
            }
            session
        };
        let grok_idle = include_bytes!("first_message_samples/grok-1.ansi");
        let agy_trust = include_bytes!("first_message_samples/agy-1.ansi");

        for mode in ["recovered", "resumed", "unheard"] {
            let mut codex = make(Some("codex"), Some("codex"), mode);
            codex.append_output(IDLE.as_bytes());
            assert_eq!(codex.first_message_provider(), Ok("codex"), "{mode}");

            let mut grok = make(Some("grok"), Some("grok"), mode);
            grok.append_output(grok_idle);
            assert_eq!(grok.first_message_provider(), Ok("grok"), "{mode}");

            // Plain shell or mismatched child process must never be treated as an Agent.
            for (declared, detected) in [
                (None, None),
                (None, Some("codex")),
                (Some("codex"), None),
                (Some("codex"), Some("claude")),
            ] {
                let mut shell = make(declared, detected, mode);
                shell.append_output(IDLE.as_bytes());
                assert!(shell.unreported_agent().is_none(), "{mode}: {declared:?}/{detected:?}");
                assert!(shell.first_message_provider().is_err());
            }

            // Loading screens wait with UNKNOWN.
            for raw in [&b""[..], b"\x1b[2J", b"\x1b[?25l", b"\x1b[?2026h"] {
                let mut loading = make(Some("codex"), Some("codex"), mode);
                loading.append_output(raw);
                assert_eq!(loading.first_message_provider(), Err(UNKNOWN), "{mode}");
            }

            // Every blocker returns its explicit explanation.
            for (bytes, expected) in [
                (REVIEW_SCREEN.as_bytes(), REVIEW),
                (&agy_trust[..], TRUST),
                (&b"Trust this folder?"[..], TRUST),
                (&b"Sign in to continue"[..], LOGIN),
                (&b"Rate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model"[..], QUOTA_MENU),
                (&b"Do you want to proceed?"[..], CONFIRM),
            ] {
                let mut blocked = make(Some("codex"), Some("codex"), mode);
                blocked.append_output(bytes);
                assert_eq!(blocked.first_message_provider(), Err(expected), "{mode}");
            }
        }

        // Agents must never match Codex's idle screen, and agents without
        // verified idle-screen captures stay fail-closed.
        for agent in [
            "claude",
            "vibe",
            "copilot",
            "cursor",
            "agy",
            "opencode",
            "opencode2",
            "pi",
            "amp",
            "devin",
            "fx",
        ] {
            let mut session = make(Some(agent), Some(agent), "unheard");
            session.append_output(IDLE.as_bytes());
            assert_eq!(session.first_message_provider(), Err(UNKNOWN), "{agent}");
        }
    }

    #[test]
    fn captured_agy_claude_devin_copilot_idle_and_refusal_screens() {
        let check = |agent: &str, raw: &[u8]| {
            let text = String::from_utf8_lossy(raw);
            check_prompt(agent, &text, (80, 24), true)
        };
        let append = |base: &[u8], suffix: &[u8]| {
            let mut combined = base.to_vec();
            combined.extend_from_slice(suffix);
            combined
        };

        let cases: &[(&str, &[u8], &[u8], &[(&str, &[u8], &'static str)])] = &[
            (
                "agy",
                include_bytes!("first_message_samples/agy-idle.ansi"),
                b"\x1b[13;3H",
                &[
                    ("loading", include_bytes!("first_message_samples/agy-loading.ansi"), UNKNOWN),
                    ("trust-1", include_bytes!("first_message_samples/agy-1.ansi"), TRUST),
                    ("trust-2", include_bytes!("first_message_samples/agy-2.ansi"), TRUST),
                    ("tos", include_bytes!("first_message_samples/agy-tos.ansi"), UNKNOWN),
                    ("theme", include_bytes!("first_message_samples/agy-theme.ansi"), CONFIRM),
                ],
            ),
            (
                "claude",
                include_bytes!("first_message_samples/claude-idle.ansi"),
                b"\x1b[22;3H",
                &[
                    ("loading", include_bytes!("first_message_samples/claude-loading.ansi"), UNKNOWN),
                    ("trust", include_bytes!("first_message_samples/claude-trust.ansi"), TRUST),
                    ("onboarding", include_bytes!("first_message_samples/claude-onboarding.ansi"), UNKNOWN),
                ],
            ),
            (
                "devin",
                include_bytes!("first_message_samples/devin-idle.ansi"),
                b"\x1b[13;3H",
                &[
                    ("loading", include_bytes!("first_message_samples/devin-loading.ansi"), UNKNOWN),
                    ("trust", include_bytes!("first_message_samples/devin-trust.ansi"), TRUST),
                ],
            ),
            (
                "copilot",
                include_bytes!("first_message_samples/copilot-idle.ansi"),
                b"\x1b[22;3H",
                &[
                    ("loading", include_bytes!("first_message_samples/copilot-loading.ansi"), UNKNOWN),
                    ("trust", include_bytes!("first_message_samples/copilot-trust.ansi"), TRUST),
                ],
            ),
        ];

        for &(agent, idle, cursor_home, live_refusals) in cases {
            assert_eq!(check(agent, idle), Ok(()), "{agent} real idle");
            for &(label, raw, expected) in live_refusals {
                assert_eq!(check(agent, raw), Err(expected), "{agent} live {label}");
            }
            // Draft typed with default foreground (cursor moved right or moved back to col 2).
            let draft_moved = append(idle, b"\x1b[mdraft");
            assert_eq!(check(agent, &draft_moved), Err(UNKNOWN), "{agent} draft moved");
            let draft_at_col2 = append(&append(idle, b"\x1b[mdraft"), cursor_home);
            assert_eq!(check(agent, &draft_at_col2), Err(UNKNOWN), "{agent} draft at col 2");
            // Working, unknown question, hidden cursor, incomplete paint.
            assert_eq!(
                check(agent, &append(&append(idle, b"\x1b[2;1Hesc to interrupt"), cursor_home)),
                Err(UNKNOWN),
                "{agent} working"
            );
            assert_eq!(
                check(agent, &append(&append(idle, b"\x1b[2;1HWhich option?"), cursor_home)),
                Err(UNKNOWN),
                "{agent} question"
            );
            assert_eq!(
                check(agent, &append(idle, b"\x1b[?25l")),
                Err(UNKNOWN),
                "{agent} hidden cursor"
            );
            assert_eq!(
                check(agent, &append(idle, b"\x1b[?2026h")),
                Err(UNKNOWN),
                "{agent} incomplete paint"
            );
            // Login, quota menu, confirm.
            assert_eq!(
                check(agent, &append(&append(idle, b"\x1b[2;1HPlease sign in"), cursor_home)),
                Err(LOGIN),
                "{agent} login"
            );
            assert_eq!(
                check(
                    agent,
                    &append(
                        &append(idle, b"\x1b[2;1HRate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model"),
                        cursor_home
                    )
                ),
                Err(QUOTA_MENU),
                "{agent} quota menu"
            );
            assert_eq!(
                check(agent, &append(&append(idle, b"\x1b[2;1HDo you want to proceed?"), cursor_home)),
                Err(CONFIRM),
                "{agent} confirm"
            );
            // Cross-agent isolation: Codex idle must never pass as another Agent.
            assert_eq!(check(agent, IDLE.as_bytes()), Err(UNKNOWN), "{agent} vs codex");
        }

        // Real Claude classic idle screen carries `?` inside dimmed placeholder text.
        let claude_classic = include_bytes!("first_message_samples/claude-idle-classic.ansi");
        assert_eq!(check("claude", claude_classic), Ok(()));
        // A real non-dim `?` typed into Claude's composer must still be rejected.
        let claude_draft_q = append(&append(claude_classic, b"\x1b[mwhy?"), b"\x1b[11;3H");
        assert_eq!(check("claude", &claude_draft_q), Err(UNKNOWN));
        // Real approval prompts in agy outside `auto-approved` must still be rejected.
        let agy_approve = append(
            include_bytes!("first_message_samples/agy-idle.ansi"),
            b"\x1b[2;1HApprove deployment\x1b[13;3H",
        );
        assert_eq!(check("agy", &agy_approve), Err(CONFIRM));
    }
}
