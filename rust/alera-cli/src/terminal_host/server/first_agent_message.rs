//! A fresh launch is eligible for one message, never for global Agent control.
use super::agent_screen::{
    blocker, idle_prompt, parse, rows_plain, stopped_worker, AgentScreen, Question,
};
use crate::terminal_host::session::Session;
use alera_core::agent_descriptor::canonical_agent_id;

const UNKNOWN: &str = "Cannot verify an idle Agent prompt. Check the Terminal for a question or sign-in. Nothing was sent.";
const DRAFT: &str = "draft";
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
        std::str::from_utf8(slice)
            .map(str::to_owned)
            .map_err(|_| UNKNOWN)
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

/// Why a screen with this state gets no message.
fn refusal(found: AgentScreen) -> &'static str {
    match found {
        AgentScreen::Asking(Question::HooksReview) => REVIEW,
        AgentScreen::Asking(Question::Trust) => TRUST,
        AgentScreen::Asking(Question::SignIn) => LOGIN,
        AgentScreen::Asking(Question::Confirm) => CONFIRM,
        AgentScreen::QuotaMenu => QUOTA_MENU,
        AgentScreen::UserText => DRAFT,
        AgentScreen::EmptyComposer | AgentScreen::Working | AgentScreen::Unknown => UNKNOWN,
    }
}

fn require_empty_composer(found: AgentScreen) -> Result<(), &'static str> {
    match found {
        AgentScreen::EmptyComposer => Ok(()),
        other => Err(refusal(other)),
    }
}

pub(super) fn check_idle_prompt(
    agent: &str,
    raw: &str,
    dims: (u16, u16),
) -> Result<(), &'static str> {
    check_prompt(agent, raw, dims, true)
}

/// Verifies an empty idle composer after the Agent stopped on its own with an
/// OSC 7501 `state=error`. Blocking states, menus, drafts, and incomplete
/// paints still fail closed.
pub(super) fn check_idle_prompt_after_agent_error(
    agent: &str,
    raw: &str,
    dims: (u16, u16),
) -> Result<(), &'static str> {
    require_empty_composer(idle_prompt(agent, raw, dims, true))
}

pub(super) fn check_prompt_blockers(raw: &str, dims: (u16, u16)) -> Result<(), &'static str> {
    check_prompt("", raw, dims, false)
}

fn check_prompt(
    agent: &str,
    raw: &str,
    dims: (u16, u16),
    require_prompt: bool,
) -> Result<(), &'static str> {
    if require_prompt {
        return require_empty_composer(idle_prompt(agent, raw, dims, false));
    }
    match blocker(agent, raw, dims) {
        None => Ok(()),
        Some(found) => Err(refusal(found)),
    }
}

/// Checks a `Stopped` worker screen before the legacy `AFTER_INTERRUPT`
/// bypass sends a queued message. Blocks on known menus/prompts and confirmed
/// composer drafts, while returning `Ok(())` for unrecognizable screens so
/// Agents without verified idle captures never queue forever.
pub(super) fn check_stopped_worker_screen(
    agent: &str,
    raw: &str,
    dims: (u16, u16),
) -> Result<(), &'static str> {
    // A message is typed when this says Ok, so what cannot be rendered waits.
    match stopped_worker(agent, raw, dims) {
        None => Err(UNKNOWN),
        Some(AgentScreen::EmptyComposer | AgentScreen::Working | AgentScreen::Unknown) => Ok(()),
        Some(found) => Err(refusal(found)),
    }
}

/// Text on the screen `vt100` rebuilds from `raw`.
/// A later paint drops what it covers, so this is not the output history.
/// None when the size cannot be read. That must not count as the exit line.
/// The size limit matches `check_prompt`.
pub(super) fn visible_screen_text(raw: &str, dims: (u16, u16)) -> Option<String> {
    let (cols, rows) = dims;
    let terminal = parse(raw.as_bytes(), dims)?;
    Some(rows_plain(terminal.screen(), cols, 0, rows, None))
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
        let scrollback = format!("{IDLE}\x1b[16;1HChoose an account?\x1b[21;3H");
        assert_eq!(check_prompt("codex", &scrollback, (80, 24), true), Ok(()));
        let below = format!("{IDLE}\x1b[22;1HChoose an account?\x1b[21;3H");
        assert_eq!(check_prompt("codex", &below, (80, 24), true), Err(UNKNOWN));
        let adjacent_working =
            format!("{IDLE}\x1b[20;1H• Working (3s • esc to interrupt)\x1b[21;3H");
        assert_eq!(
            check_prompt("codex", &adjacent_working, (80, 24), true),
            Err(UNKNOWN)
        );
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
        assert_eq!(check(&format!("{IDLE}\x1b[2;3HSign in\x1b[21;3H")), Ok(()));
        assert_eq!(
            check(&format!("{IDLE}\x1b[22;3HSign in\x1b[21;3H")),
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
                assert!(
                    shell.unreported_agent().is_none(),
                    "{mode}: {declared:?}/{detected:?}"
                );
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
                (
                    &b"Rate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model"[..],
                    QUOTA_MENU,
                ),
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

        type Followup = (&'static str, &'static [u8], &'static str);
        type CapturedScreen = (
            &'static str,
            &'static [u8],
            &'static [u8],
            u16,
            u16,
            &'static [Followup],
        );
        let cases: &[CapturedScreen] = &[
            (
                "agy",
                include_bytes!("first_message_samples/agy-idle.ansi"),
                b"\x1b[13;3H",
                11,
                16,
                &[
                    (
                        "loading",
                        include_bytes!("first_message_samples/agy-loading.ansi"),
                        UNKNOWN,
                    ),
                    (
                        "trust-1",
                        include_bytes!("first_message_samples/agy-1.ansi"),
                        TRUST,
                    ),
                    (
                        "trust-2",
                        include_bytes!("first_message_samples/agy-2.ansi"),
                        TRUST,
                    ),
                    (
                        "tos",
                        include_bytes!("first_message_samples/agy-tos.ansi"),
                        UNKNOWN,
                    ),
                    (
                        "theme",
                        include_bytes!("first_message_samples/agy-theme.ansi"),
                        CONFIRM,
                    ),
                ],
            ),
            (
                "claude",
                include_bytes!("first_message_samples/claude-idle.ansi"),
                b"\x1b[22;3H",
                20,
                24,
                &[
                    (
                        "loading",
                        include_bytes!("first_message_samples/claude-loading.ansi"),
                        UNKNOWN,
                    ),
                    (
                        "trust",
                        include_bytes!("first_message_samples/claude-trust.ansi"),
                        TRUST,
                    ),
                    (
                        "onboarding",
                        include_bytes!("first_message_samples/claude-onboarding.ansi"),
                        UNKNOWN,
                    ),
                ],
            ),
            (
                "devin",
                include_bytes!("first_message_samples/devin-idle.ansi"),
                b"\x1b[13;3H",
                11,
                16,
                &[
                    (
                        "loading",
                        include_bytes!("first_message_samples/devin-loading.ansi"),
                        UNKNOWN,
                    ),
                    (
                        "trust",
                        include_bytes!("first_message_samples/devin-trust.ansi"),
                        TRUST,
                    ),
                ],
            ),
            (
                "copilot",
                include_bytes!("first_message_samples/copilot-idle.ansi"),
                b"\x1b[22;3H",
                20,
                24,
                &[
                    (
                        "loading",
                        include_bytes!("first_message_samples/copilot-loading.ansi"),
                        UNKNOWN,
                    ),
                    (
                        "trust",
                        include_bytes!("first_message_samples/copilot-trust.ansi"),
                        TRUST,
                    ),
                ],
            ),
        ];

        for &(agent, idle, cursor_home, adjacent_row, below_or_footer_row, live_refusals) in cases {
            let inject = |row: u16, text: &str| {
                let mut combined = idle.to_vec();
                combined.extend_from_slice(format!("\x1b[{row};1H\x1b[K{text}").as_bytes());
                combined.extend_from_slice(cursor_home);
                combined
            };
            assert_eq!(check(agent, idle), Ok(()), "{agent} real idle");
            for &(label, raw, expected) in live_refusals {
                assert_eq!(check(agent, raw), Err(expected), "{agent} live {label}");
            }
            // Draft typed with default foreground (cursor moved right or moved back to col 2).
            let draft_moved = append(idle, b"\x1b[mdraft");
            assert_eq!(
                check(agent, &draft_moved),
                Err(UNKNOWN),
                "{agent} draft moved"
            );
            let draft_at_col2 = append(&append(idle, b"\x1b[mdraft"), cursor_home);
            assert_eq!(
                check(agent, &draft_at_col2),
                Err(UNKNOWN),
                "{agent} draft at col 2"
            );
            // Prior conversation at row 2 must not falsely block a verified idle composer.
            for scrollback in [
                "Which option?",
                "Please sign in",
                "Rate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model",
                "Do you want to proceed?",
            ] {
                assert_eq!(
                    check(agent, &inject(2, scrollback)),
                    Ok(()),
                    "{agent} scrollback {scrollback}"
                );
            }
            // Working, unknown question, hidden cursor, incomplete paint.
            assert_eq!(
                check(agent, &inject(adjacent_row, "esc to interrupt")),
                Err(UNKNOWN),
                "{agent} working adjacent"
            );
            assert_eq!(
                check(agent, &inject(below_or_footer_row, "Which option?")),
                Err(UNKNOWN),
                "{agent} question below/footer"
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
            // Login, quota menu, confirm below/replacing footer.
            assert_eq!(
                check(agent, &inject(below_or_footer_row, "Please sign in")),
                Err(LOGIN),
                "{agent} login"
            );
            assert_eq!(
                check(
                    agent,
                    &inject(
                        below_or_footer_row,
                        "Rate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model"
                    )
                ),
                Err(QUOTA_MENU),
                "{agent} quota menu"
            );
            assert_eq!(
                check(
                    agent,
                    &inject(below_or_footer_row, "Do you want to proceed?")
                ),
                Err(CONFIRM),
                "{agent} confirm"
            );
            // Cross-agent isolation: Codex idle must never pass as another Agent.
            assert_eq!(
                check(agent, IDLE.as_bytes()),
                Err(UNKNOWN),
                "{agent} vs codex"
            );
        }

        // Real Claude classic idle screen carries `?` inside dimmed placeholder text.
        let claude_classic = include_bytes!("first_message_samples/claude-idle-classic.ansi");
        assert_eq!(check("claude", claude_classic), Ok(()));
        // A real non-dim `?` typed into Claude's composer must still be rejected.
        let claude_draft_q = append(&append(claude_classic, b"\x1b[mwhy?"), b"\x1b[11;3H");
        assert_eq!(check("claude", &claude_draft_q), Err(UNKNOWN));
        // Scrollback mentioning approve passes, while approval below footer is still rejected.
        let agy_idle = include_bytes!("first_message_samples/agy-idle.ansi");
        let agy_approve_chat = append(agy_idle, b"\x1b[2;1HApprove deployment\x1b[13;3H");
        assert_eq!(check("agy", &agy_approve_chat), Ok(()));
        let agy_approve_below = append(agy_idle, b"\x1b[16;1HApprove deployment\x1b[13;3H");
        assert_eq!(check("agy", &agy_approve_below), Err(CONFIRM));
    }

    #[test]
    fn long_scrollback_above_verified_idle_composer_allows_chat_and_blocks_adjacent_ui() {
        let check = |agent: &str, raw: &[u8]| {
            let text = String::from_utf8_lossy(raw);
            check_prompt(agent, &text, (80, 24), true)
        };
        let conversation: &[&str] = &[
            "User: 前一段對話問這個錯誤怎麼修？",
            "Assistant: Check whether the service asked you to sign in first.",
            "User: 如果遇到 rate limit 要不要自動重試？",
            "Assistant: Only retry after reset; do not approve unknown upgrades.",
            "User: 這裡為什麼出現 trust this folder 警告？",
            "Assistant: That was an older log line quoted from stdout.",
            "┌──────────────────────────┐",
            "│ fn need_approve() -> bool│",
            "│ // sign in / rate limit? │",
            "└──────────────────────────┘",
            "User: 中文測試：這段內容包含問號？approve、sign in、rate limit、trust this。",
            "Assistant: 已收到，以下框線是程式碼範例不是互動選單：",
            "┌──────┐",
            "│ ok   │",
            "└──────┘",
            "User: 對話繼續往下捲動，應該還是可以直接送訊息嗎？",
            "Assistant: Yes, as long as the composer stays empty and idle.",
            "User: 最後一行提到 approve、sign in、rate limit、trust this，還有問號？",
            "┌───┐ │ code │ └───┘",
            "Assistant: 結尾是中文與問號？approve sign in rate limit trust this",
        ];

        struct Case<'a> {
            label: &'a str,
            agent: &'a str,
            idle: &'a [u8],
            shift_to_bottom: &'a [u8],
            top_0based: u16,
            prompt_0based: (u16, u16),
            footer_1based: u16,
            check_footer_working: bool,
        }

        let cases = [
            Case {
                label: "codex",
                agent: "codex",
                idle: include_bytes!("first_message_samples/codex-3.ansi"),
                shift_to_bottom: b"",
                top_0based: 20,
                prompt_0based: (20, 2),
                footer_1based: 24,
                check_footer_working: true,
            },
            Case {
                label: "grok",
                agent: "grok",
                idle: include_bytes!("first_message_samples/grok-1.ansi"),
                shift_to_bottom: b"",
                top_0based: 14,
                prompt_0based: (19, 6),
                footer_1based: 20,
                check_footer_working: true,
            },
            Case {
                label: "agy-default",
                agent: "agy",
                idle: include_bytes!("first_message_samples/agy-idle.ansi"),
                shift_to_bottom: b"",
                top_0based: 11,
                prompt_0based: (12, 2),
                footer_1based: 15,
                check_footer_working: true,
            },
            Case {
                label: "agy-scrolled-bottom",
                agent: "agy",
                idle: include_bytes!("first_message_samples/agy-idle.ansi"),
                shift_to_bottom: b"\x1b[1;1H\x1b[9L\x1b[22;3H",
                top_0based: 20,
                prompt_0based: (21, 2),
                footer_1based: 24,
                check_footer_working: true,
            },
            Case {
                label: "claude-default",
                agent: "claude",
                idle: include_bytes!("first_message_samples/claude-idle.ansi"),
                shift_to_bottom: b"",
                top_0based: 20,
                prompt_0based: (21, 2),
                footer_1based: 24,
                check_footer_working: true,
            },
            Case {
                label: "claude-classic-scrolled-bottom",
                agent: "claude",
                idle: include_bytes!("first_message_samples/claude-idle-classic.ansi"),
                shift_to_bottom: b"\x1b[1;1H\x1b[11L\x1b[22;3H",
                top_0based: 20,
                prompt_0based: (21, 2),
                footer_1based: 24,
                check_footer_working: true,
            },
            Case {
                label: "devin-default",
                agent: "devin",
                idle: include_bytes!("first_message_samples/devin-idle.ansi"),
                shift_to_bottom: b"",
                top_0based: 11,
                prompt_0based: (12, 2),
                footer_1based: 15,
                check_footer_working: true,
            },
            Case {
                label: "devin-scrolled-bottom",
                agent: "devin",
                idle: include_bytes!("first_message_samples/devin-idle.ansi"),
                shift_to_bottom: b"\x1b[1;1H\x1b[9L\x1b[22;3H",
                top_0based: 20,
                prompt_0based: (21, 2),
                footer_1based: 24,
                check_footer_working: true,
            },
            Case {
                label: "copilot",
                agent: "copilot",
                idle: include_bytes!("first_message_samples/copilot-idle.ansi"),
                shift_to_bottom: b"",
                top_0based: 20,
                prompt_0based: (21, 2),
                footer_1based: 24,
                check_footer_working: true,
            },
        ];

        for case in cases {
            let cursor_home = format!(
                "\x1b[{};{}H",
                case.prompt_0based.0 + 1,
                case.prompt_0based.1 + 1
            );
            let mut base = case.idle.to_vec();
            base.extend_from_slice(case.shift_to_bottom);
            let visible_count = usize::from(case.top_0based);
            let start = conversation.len().saturating_sub(visible_count);
            for (idx, line) in conversation[start..].iter().enumerate() {
                let row_1based = idx + 1;
                base.extend_from_slice(format!("\x1b[{row_1based};1H\x1b[K{line}").as_bytes());
            }
            base.extend_from_slice(cursor_home.as_bytes());

            let mut parser = vt100::Parser::new(24, 80, 0);
            parser.process(&base);
            assert_eq!(
                parser.screen().cursor_position(),
                case.prompt_0based,
                "{} cursor position",
                case.label
            );
            assert_eq!(
                check(case.agent, &base),
                Ok(()),
                "{} long scrollback should allow",
                case.label
            );

            let adjacent_1based = case.top_0based;
            let with_row = |row_1based: u16, text: &str| {
                let mut raw = base.clone();
                raw.extend_from_slice(format!("\x1b[{row_1based};1H\x1b[K{text}").as_bytes());
                raw.extend_from_slice(cursor_home.as_bytes());
                raw
            };
            for (label, text, expected) in [
                ("working-interrupt", "esc to interrupt", UNKNOWN),
                ("working-cancel", "esc to cancel", UNKNOWN),
                ("working-starting", "Starting session...", UNKNOWN),
                ("working-loading", "loading: model", UNKNOWN),
                ("menu-nav", "↑/↓ Navigate · enter Confirm", CONFIRM),
                ("menu-choice", "> 1. Continue", CONFIRM),
                ("menu-yesno", "Continue? Yes/No", CONFIRM),
                ("menu-permission", "Permission required", CONFIRM),
                ("hook-review", "Hooks need review", REVIEW),
                (
                    "quota-menu",
                    "Rate limit exceeded · Upgrade to Pro",
                    QUOTA_MENU,
                ),
            ] {
                assert_eq!(
                    check(case.agent, &with_row(adjacent_1based, text)),
                    Err(expected),
                    "{} adjacent {label}",
                    case.label
                );
            }

            if case.top_0based >= 2 {
                assert_eq!(
                    check(
                        case.agent,
                        &with_row(case.top_0based - 1, "• Working (5s • esc to interrupt)")
                    ),
                    Err(UNKNOWN),
                    "{} guard_top working bar",
                    case.label
                );
            }

            if case.check_footer_working {
                assert_eq!(
                    check(
                        case.agent,
                        &with_row(case.footer_1based, "esc to interrupt")
                    ),
                    Err(UNKNOWN),
                    "{} footer working bar",
                    case.label
                );
            }

            for (label, text, expected) in [
                ("replace-trust", "Trust this folder?", TRUST),
                ("replace-login", "Please sign in to continue", LOGIN),
                (
                    "replace-quota",
                    "Rate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model",
                    QUOTA_MENU,
                ),
                ("replace-confirm", "Do you want to proceed?", CONFIRM),
            ] {
                let mut replaced = base.clone();
                replaced.extend_from_slice(format!("\x1b[2J\x1b[1;1H{text}").as_bytes());
                assert_eq!(
                    check(case.agent, &replaced),
                    Err(expected),
                    "{} {label}",
                    case.label
                );
            }
        }
    }

    #[test]
    fn self_stopped_check_allows_osc_error_only_on_verified_empty_composer() {
        let idle = include_bytes!("first_message_samples/devin-idle.ansi");
        let trust = include_bytes!("first_message_samples/devin-trust.ansi");
        let with_osc = |base: &[u8], osc: &str| {
            let mut raw = base.to_vec();
            raw.extend_from_slice(osc.as_bytes());
            String::from_utf8_lossy(&raw).into_owned()
        };
        let error_screen = with_osc(
            idle,
            "\x1b]7501;state=error:reason=Model returned no response\x07",
        );
        assert_eq!(
            check_idle_prompt("devin", &error_screen, (80, 24)),
            Err(UNKNOWN)
        );
        assert_eq!(
            check_idle_prompt_after_agent_error("devin", &error_screen, (80, 24)),
            Ok(())
        );

        let mut draft = error_screen.clone();
        draft.push_str("\x1b[mhalf typed");
        assert_eq!(
            check_idle_prompt_after_agent_error("devin", &draft, (80, 24)),
            Err(UNKNOWN)
        );
        for osc in [
            "\x1b]7501;state=blocked:kind=permission\x07",
            "\x1b]7501;state=waiting\x07",
        ] {
            let blocked = with_osc(idle, osc);
            assert_eq!(
                check_idle_prompt_after_agent_error("devin", &blocked, (80, 24)),
                Err(CONFIRM)
            );
        }
        let trust_screen = with_osc(trust, "\x1b]7501;state=error\x07");
        assert_eq!(
            check_idle_prompt_after_agent_error("devin", &trust_screen, (80, 24)),
            Err(TRUST)
        );
        for (text, expected) in [
            ("Please sign in", LOGIN),
            (
                "Rate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model",
                QUOTA_MENU,
            ),
            ("Do you want to proceed?", CONFIRM),
        ] {
            let screen = format!("{error_screen}\x1b[16;1H\x1b[K{text}\x1b[13;3H");
            assert_eq!(
                check_idle_prompt_after_agent_error("devin", &screen, (80, 24)),
                Err(expected),
                "{text}"
            );
        }
    }

    #[test]
    fn stopped_worker_screen_blocks_menus_and_drafts_but_allows_unrecognized() {
        let devin = include_str!("first_message_samples/devin-idle.ansi");
        let codex = include_str!("first_message_samples/codex-3.ansi");
        let claude = include_str!("first_message_samples/claude-idle.ansi");
        let agy = include_str!("first_message_samples/agy-idle.ansi");
        let grok = include_str!("first_message_samples/grok-1.ansi");
        for (agent, screen) in [
            ("devin", devin),
            ("codex", codex),
            ("claude", claude),
            ("agy", agy),
            ("grok", grok),
        ] {
            assert_eq!(
                check_stopped_worker_screen(agent, screen, (80, 24)),
                Ok(()),
                "{agent} idle"
            );
            // The Grok capture wraps at this size, so its input row is not the
            // cursor row and typed text has to be placed inside the box.
            let draft = if agent == "grok" {
                format!("{screen}\x1b[m\x1b[16;68Hhalf typed\x1b[20;17H")
            } else {
                format!("{screen}\x1b[mhalf typed")
            };
            let visible = visible_screen_text(&draft, (80, 24)).unwrap_or_default();
            assert_eq!(
                check_stopped_worker_screen(agent, &draft, (80, 24)),
                Err(DRAFT),
                "{agent} draft: {visible:?}"
            );
        }
        assert_eq!(check_stopped_worker_screen("vibe", "", (80, 24)), Ok(()));
        assert_eq!(
            check_stopped_worker_screen("codex", "", (0, 24)),
            Err(UNKNOWN)
        );
        assert_eq!(
            check_stopped_worker_screen("codex", "done\r\n", (80, 24)),
            Ok(())
        );
        assert_eq!(
            check_stopped_worker_screen(
                "devin",
                &format!("{devin}\x1b]7501;state=error:reason=empty\x07"),
                (80, 24)
            ),
            Ok(())
        );
        assert_eq!(
            check_stopped_worker_screen("codex", REVIEW_SCREEN, (80, 24)),
            Err(REVIEW)
        );
        assert_eq!(
            check_stopped_worker_screen(
                "devin",
                include_str!("first_message_samples/devin-trust.ansi"),
                (80, 24)
            ),
            Err(TRUST)
        );
        for (text, expected) in [
            ("Please sign in", LOGIN),
            (
                "Rate limit exceeded\r\n> 1. Upgrade to Pro\r\n2. Switch model",
                QUOTA_MENU,
            ),
            ("Do you want to proceed?", CONFIRM),
        ] {
            let screen = format!("{devin}\x1b[16;1H\x1b[K{text}\x1b[13;3H");
            assert_eq!(
                check_stopped_worker_screen("devin", &screen, (80, 24)),
                Err(expected),
                "{text}"
            );
        }
        assert_eq!(
            check_stopped_worker_screen(
                "devin",
                &format!("{devin}\x1b]7501;state=blocked:kind=permission\x07"),
                (80, 24)
            ),
            Err(CONFIRM)
        );
    }
}
