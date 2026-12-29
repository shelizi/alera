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
const CONFIRM: &str =
    "The Agent is waiting for user confirmation in its Terminal. Nothing was sent.";

impl Session {
    pub(super) fn unreported_agent(&self) -> Option<&'static str> {
        self.agent_identity.first_message_start?;
        let agent = canonical_agent_id(self.agent_identity.declared.as_deref()?)?;
        (self.running()
            && !self.recovered
            && self.agent_identity.resumed.is_none()
            && self
                .agent_identity
                .detected
                .is_none_or(|seen| seen == agent))
        .then_some(agent)
    }

    pub(super) fn first_message_provider(&self) -> Result<&'static str, &'static str> {
        let agent = self.unreported_agent().ok_or("No Agent has reported from this Terminal and no fresh Agent launch is available. Nothing was sent.")?;
        if self.agent_identity.first_message_sent {
            return Err("The first message was already submitted. Wait for the Agent to report.");
        }
        let start = self.agent_identity.first_message_start.ok_or(UNKNOWN)?;
        let (oldest, end) = self.output_stream_range();
        let total = end.saturating_sub(start);
        let size = total.min(65536) as usize;
        let (_, a, b) = self.snapshot_tail_segments(size);
        let output = [a, b].concat();
        let raw = std::str::from_utf8(&output).map_err(|_| UNKNOWN)?;
        check_prompt(agent, raw, true)?;
        if (start < oldest || total > 65536) && !raw.contains("\x1b[2J") {
            return Err(UNKNOWN);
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
        let (_, a, b) = self.snapshot_tail_segments(size);
        let tail = [a, b].concat();
        check_prompt("", &String::from_utf8_lossy(&tail), false).is_err()
    }
}

fn check_prompt(agent: &str, raw: &str, require_prompt: bool) -> Result<(), &'static str> {
    // A clear replaces the screen. Older scrollback cannot establish readiness.
    let raw = raw.to_ascii_lowercase();
    let screen = raw.rsplit("\x1b[2J").next().unwrap_or_default();
    static ESCAPES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\))").unwrap()
    });
    let text = ESCAPES.replace_all(screen, " ");
    let plain = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let has = |words: &[&str]| words.iter().any(|word| plain.contains(word));
    if has(&[
        "hooks need review",
        "hooks are new or changed",
        "review hooks",
    ]) {
        return Err(REVIEW);
    }
    if has(&[
        "trust this",
        "trust the contents",
        "trust files",
        "trust the files",
        "folder trust",
    ]) {
        return Err(TRUST);
    }
    if has(&[
        "sign in",
        "sign-in",
        "log in",
        "login",
        "authenticate",
        "authentication",
        "api key",
        "authorize",
    ]) {
        return Err(LOGIN);
    }
    if let Some((_, status)) = raw.rsplit_once("\x1b]7501;") {
        let status = status.split(['\x07', '\x1b']).next().unwrap_or_default();
        if status.contains("state=blocked") || status.contains("state=waiting") {
            return Err(if status.contains("hook") {
                REVIEW
            } else {
                CONFIRM
            });
        }
        if status.contains("state=")
            && !status.contains("state=idle")
            && !status.contains("state=ready")
        {
            return Err(UNKNOWN);
        }
    }
    if has(&[
        "confirm",
        "permission required",
        "grant permission",
        "approve",
        "allow ",
        "do you ",
        "would you ",
        "press enter",
        "yes/no",
        "y/n",
        "accept ",
        "continue?",
        "select an option",
    ]) {
        return Err(CONFIRM);
    }
    if plain.contains('\x1b')
        || screen
            .rsplit_once("\x1b[?2004l")
            .is_some_and(|(_, tail)| !tail.contains("\x1b[?2004h"))
        || screen
            .rsplit_once("\x1b[?1049l")
            .is_some_and(|(_, tail)| !tail.contains("\x1b[?1049h"))
    {
        return Err(UNKNOWN);
    }
    if !require_prompt {
        return Ok(());
    }
    // Only accept a known composer or footer at the end of the latest paint.
    let last = plain.trim_end_matches([' ', '│', '┃', '─', '╯', '┘', '.', '…']);
    let ends = |words: &[&str]| words.iter().any(|word| last.ends_with(word));
    let ready = match agent {
        "codex" => last.contains('›') && ends(&["? for shortcuts", "context left"]),
        "grok" => {
            ends(&[
                "ask grok",
                "ask grok anything",
                "what can i help you with?",
                "type a request",
            ]) || (last.contains('❯') && ends(&["? for shortcuts"]))
        }
        "agy" => ends(&[
            "type a request",
            "what can i help you with?",
            "ask antigravity",
            "ask antigravity anything",
        ]),
        _ => false,
    };
    if ready {
        Ok(())
    } else {
        Err(UNKNOWN)
    }
}
