//! Rendered terminal screen snapshots, key encoding, and fail-closed safety
//! classification for the lead's key-sending tool.
use super::first_agent_message::{
    CONFIRM_PHRASES, HOOK_REVIEW_PHRASES, LOGIN_PHRASES, TRUST_PHRASES,
};
use super::folder_trust_prompt::folder_trust_prompt;
use super::terminal_model_picker::{open_picker, Page};
use alera_core::runtime::redact_known_patterns;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

pub(super) const MAX_KEYS: usize = 16;
pub(super) const MAX_RENDER_BYTES: usize = 128 * 1024;
const MAX_RETURNED_LINES: usize = 60;
const MAX_RETURNED_CHARS: usize = 3500;
pub(super) const MAX_NOTE_CHARS: usize = 180;

const PERMISSION_REASON: &str =
    "This screen asks for permission or confirmation. Ask the user to handle it in the Terminal.";
const HOOKS_REASON: &str =
    "Hooks review requires the user. Ask the user to handle it in the Terminal.";
const LOGIN_REASON: &str =
    "Account sign-in or authentication requires the user. Ask the user to handle it in the Terminal.";
const BILLING_REASON: &str =
    "Billing, upgrade, or purchase prompts require the user. Ask the user to handle it in the Terminal.";
const QUOTA_DISMISS_REASON: &str =
    "This menu mentions billing or upgrades. Only Esc or Ctrl+c is allowed to close it without confirming a paid option.";
const PAID_MODEL_REASON: &str =
    "This model may cost money. Only Esc or Ctrl+c is allowed here. Ask the user to choose it.";
const TRUST_UNKNOWN_PATH_REASON: &str =
    "Could not verify every folder path on this trust prompt. Ask the user to handle it in the Terminal.";
const TRUST_OUTSIDE_PROJECT_REASON: &str =
    "This folder path is outside registered projects and worktrees. Ask the user to handle it in the Terminal.";

const EXTRA_LOGIN_PHRASES: &[&str] = &[
    "oauth",
    "verify your account",
    "select login method",
    "choose an account",
    "choose account",
    "log back in",
];

const STRICT_PERMISSION_PHRASES: &[&str] = &[
    "permission required",
    "grant permission",
    "allow this command",
    "allow once",
    "always allow",
    "allow access",
    "run command",
    "execute command",
    "do you want to run",
    "do you want to execute",
    "do you want to edit",
    "do you want to write",
    "do you want to delete",
    "shell command",
    "bash(",
    "powershell(",
    "sudo ",
    "elevated",
    "administrator",
    "bypass permission",
    "grant access",
    "outside workspace",
    "allow reading",
    "allow writing",
    "allow tool",
    "approve plan",
    "approve this",
];

const BILLING_PHRASES: &[&str] = &[
    "upgrade",
    "billing",
    "subscribe",
    "subscription",
    "purchase",
    "buy credits",
    "buy more",
    "buy extra usage",
    "add credits",
    "add more credits",
    "checkout",
    "payment",
    "payg",
    "add-on",
    "extra usage",
    "add funds",
    "manage plan",
    "pricing",
];

const QUOTA_MENU_PHRASES: &[&str] = &[
    "quota",
    "rate limit",
    "usage limit",
    "limit reached",
    "hit your",
    "out of credits",
    "resets at",
    "resets in",
    "5-hour limit",
    "5 hour limit",
    "weekly limit",
];

const EXTRA_TRUST_PHRASES: &[&str] = &[
    "do you trust",
    "trust folder",
    "trust workspace",
    "trust directory",
    "add directory",
    "add working directory",
    "add folder",
];

const EXTRA_AMBIGUOUS_PHRASES: &[&str] = &[
    "approval",
    "permit",
    "proceed?",
    "[y/n]",
    "(y/n)",
    "do you want to",
    "would you like to",
];

pub(super) struct RenderedScreen {
    pub(super) screen_id: String,
    pub(super) text: String,
    pub(super) truncated: bool,
    pub(super) plain_lower: String,
    pub(super) raw_lines: Vec<String>,
    pub(super) application_cursor: bool,
    pub(super) osc_status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ScreenDecision {
    AllowedMenu,
    DismissOnly {
        reason: &'static str,
    },
    Blocked {
        classification: &'static str,
        reason: &'static str,
    },
}

impl RenderedScreen {
    /// The program itself says that it waits for an answer.
    pub(super) fn reports_blocked(&self) -> bool {
        self.osc_status.as_deref().is_some_and(|status| {
            status.contains("state=blocked") || status.contains("state=waiting")
        })
    }
}

impl ScreenDecision {
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::AllowedMenu => "menu",
            Self::DismissOnly { .. } => "dismissOnly",
            Self::Blocked { classification, .. } => classification,
        }
    }

    pub(super) fn blocked_reason(&self) -> Option<&'static str> {
        match self {
            Self::AllowedMenu => None,
            Self::DismissOnly { reason } | Self::Blocked { reason, .. } => Some(reason),
        }
    }
}

pub(super) fn render_terminal_screen(
    session_instance_id: u64,
    raw: &[u8],
    (cols, rows): (u16, u16),
) -> Result<RenderedScreen, &'static str> {
    if cols == 0 || rows == 0 || usize::from(cols) * usize::from(rows) > 128 * 1024 {
        return Err("Terminal dimensions are unavailable.");
    }
    let mut parser = vt100::Parser::new(rows, cols, 0);
    parser.process(raw);
    let screen = parser.screen();
    let application_cursor = screen.application_cursor();
    let mut raw_lines: Vec<String> = screen
        .rows(0, cols)
        .map(|line| line.trim_end().to_owned())
        .collect();
    while raw_lines.last().is_some_and(|line| line.is_empty()) {
        raw_lines.pop();
    }
    let plain_lower = raw_lines
        .join(" ")
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let normalized = normalize_lines(&raw_lines);
    let mut hasher = Sha256::new();
    hasher.update(session_instance_id.to_string().as_bytes());
    hasher.update(b"\n");
    for line in &normalized {
        hasher.update(line.as_bytes());
        hasher.update(b"\n");
    }
    let digest = hasher.finalize();
    let screen_id = hex::encode(&digest[..8]);

    let (text, truncated) = compact_screen_text(&raw_lines);
    let osc_status = latest_osc_status(raw);
    Ok(RenderedScreen {
        screen_id,
        text,
        truncated,
        plain_lower,
        raw_lines,
        application_cursor,
        osc_status,
    })
}

fn compact_screen_text(raw_lines: &[String]) -> (String, bool) {
    let mut truncated = raw_lines.len() > MAX_RETURNED_LINES;
    let start = raw_lines.len().saturating_sub(MAX_RETURNED_LINES);
    let joined = raw_lines[start..].join("\n");
    let redacted = redact_secret_text(&joined);
    if redacted.chars().count() <= MAX_RETURNED_CHARS {
        return (redacted, truncated);
    }
    truncated = true;
    // Keep the bottom of the screen where active menus and prompts live.
    let chars: Vec<char> = redacted.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(MAX_RETURNED_CHARS)..]
        .iter()
        .collect();
    (tail, truncated)
}

fn normalize_lines(lines: &[String]) -> Vec<String> {
    static CLOCK_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b\d{1,2}:\d{2}(?::\d{2})?\b").unwrap());
    static DURATION_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\b(?:\d+h\s*\d+m(?:\s*\d+(?:\.\d+)?s)?|\d+m\s*\d+(?:\.\d+)?s|\d+(?:\.\d+)?s)\b",
        )
        .unwrap()
    });
    static DOTS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:\.{1,3}|…)+$").unwrap());

    let mut out = Vec::new();
    for line in lines {
        let stripped: String = line
            .chars()
            .filter(|ch| {
                !('\u{2800}'..='\u{28FF}').contains(ch)
                    && !matches!(
                        ch,
                        '✳' | '✢'
                            | '✶'
                            | '✻'
                            | '✽'
                            | '◐'
                            | '◓'
                            | '◑'
                            | '◒'
                            | '◴'
                            | '◷'
                            | '◶'
                            | '◵'
                    )
            })
            .collect();
        let no_clock = CLOCK_RE.replace_all(&stripped, "<t>");
        let no_dur = DURATION_RE.replace_all(&no_clock, "<d>");
        let collapsed = no_dur.split_whitespace().collect::<Vec<_>>().join(" ");
        let stable = DOTS_RE.replace(&collapsed, "...");
        let final_line = stable.trim();
        if !final_line.is_empty() {
            out.push(final_line.to_owned());
        }
    }
    out
}

fn latest_osc_status(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    let (_, data) = text.rsplit_once("\x1b]7501;")?;
    let (status, _) = data.split_once(['\x07', '\x1b'])?;
    Some(status.to_ascii_lowercase())
}

pub(super) fn redact_secret_text(value: &str) -> String {
    static EMAIL_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap());
    static BEARER_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)bearer\s+\S+").unwrap());
    static KEY_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:sk-[A-Za-z0-9_-]{8,}|ghp_[A-Za-z0-9]{16,}|[A-Za-z0-9_-]{32,})\b")
            .unwrap()
    });
    let base = redact_known_patterns(value);
    let step1 = EMAIL_RE.replace_all(&base, "[redacted]");
    let step2 = BEARER_RE.replace_all(&step1, "Bearer [redacted]");
    KEY_RE.replace_all(&step2, "[redacted]").into_owned()
}

pub(super) fn is_dismiss_only(keys: &[String]) -> bool {
    !keys.is_empty()
        && keys.iter().all(|key| {
            matches!(key.as_str(), "Esc" | "Escape") || key.eq_ignore_ascii_case("Ctrl+c")
        })
}

pub(super) fn encode_keys(
    keys: &[String],
    application_cursor: bool,
) -> Result<Vec<u8>, &'static str> {
    if keys.is_empty() || keys.len() > MAX_KEYS {
        return Err("Expected 1-16 keys.");
    }
    let mut bytes = Vec::with_capacity(keys.len() * 3);
    for key in keys {
        match key.as_str() {
            "Esc" | "Escape" => bytes.push(0x1b),
            "Enter" => bytes.push(b'\r'),
            "Tab" => bytes.push(b'\t'),
            "Shift+Tab" => bytes.extend_from_slice(b"\x1b[Z"),
            "Up" => bytes.extend_from_slice(if application_cursor {
                b"\x1bOA"
            } else {
                b"\x1b[A"
            }),
            "Down" => bytes.extend_from_slice(if application_cursor {
                b"\x1bOB"
            } else {
                b"\x1b[B"
            }),
            "Right" => bytes.extend_from_slice(if application_cursor {
                b"\x1bOC"
            } else {
                b"\x1b[C"
            }),
            "Left" => bytes.extend_from_slice(if application_cursor {
                b"\x1bOD"
            } else {
                b"\x1b[D"
            }),
            "Backspace" => bytes.push(0x7f),
            "Space" => bytes.push(b' '),
            other if other.len() > 5 && other[..5].eq_ignore_ascii_case("ctrl+") => {
                let rest = &other[5..];
                let mut chars = rest.chars();
                let (Some(ch), None) = (chars.next(), chars.next()) else {
                    return Err("Ctrl combination must name a single letter a-z.");
                };
                if !ch.is_ascii_alphabetic() {
                    return Err("Ctrl combination must name a single letter a-z.");
                }
                bytes.push((ch.to_ascii_lowercase() as u8 - b'a') + 1);
            }
            other => {
                let mut chars = other.chars();
                let (Some(ch), None) = (chars.next(), chars.next()) else {
                    return Err("Unsupported key name.");
                };
                if ch.is_control() {
                    return Err("Control characters must use named keys or Ctrl+<letter>.");
                }
                let mut buf = [0u8; 4];
                bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    Ok(bytes)
}

pub(super) fn classify_screen(
    screen: &RenderedScreen,
    allowed_roots: &[PathBuf],
) -> ScreenDecision {
    // A known question decides by its own folder alone. The task of the Agent
    // above it may name other folders, sign-ins or permissions.
    if !screen.reports_blocked() {
        if let Some(prompt) = folder_trust_prompt(&screen.raw_lines) {
            return if is_within_any_root(&prompt.folder, allowed_roots) {
                ScreenDecision::AllowedMenu
            } else {
                ScreenDecision::Blocked {
                    classification: "permission",
                    reason: TRUST_OUTSIDE_PROJECT_REASON,
                }
            };
        }
    }

    // Its key help names keys to confirm and cancel, and earlier messages above
    // it may name anything.
    if !screen.reports_blocked() {
        if let Some(picker) = open_picker(&screen.raw_lines) {
            return if picker.page == Page::Devin && !picker.free {
                ScreenDecision::DismissOnly {
                    reason: PAID_MODEL_REASON,
                }
            } else {
                ScreenDecision::AllowedMenu
            };
        }
    }

    let plain = &screen.plain_lower;
    let has = |words: &[&str]| words.iter().any(|word| plain.contains(word));

    if has(HOOK_REVIEW_PHRASES)
        || screen.osc_status.as_deref().is_some_and(|status| {
            status.contains("hook")
                && (status.contains("state=blocked") || status.contains("state=waiting"))
        })
    {
        return ScreenDecision::Blocked {
            classification: "permission",
            reason: HOOKS_REASON,
        };
    }

    if has(LOGIN_PHRASES) || has(EXTRA_LOGIN_PHRASES) {
        return ScreenDecision::Blocked {
            classification: "restricted",
            reason: LOGIN_REASON,
        };
    }

    if has(STRICT_PERMISSION_PHRASES)
        || screen.osc_status.as_deref().is_some_and(|status| {
            status.contains("permission")
                && (status.contains("state=blocked") || status.contains("state=waiting"))
        })
    {
        return ScreenDecision::Blocked {
            classification: "permission",
            reason: PERMISSION_REASON,
        };
    }

    if has(BILLING_PHRASES) {
        return if has(QUOTA_MENU_PHRASES)
            || super::quota_screen::classify_quota_text(plain).is_some()
        {
            ScreenDecision::DismissOnly {
                reason: QUOTA_DISMISS_REASON,
            }
        } else {
            ScreenDecision::Blocked {
                classification: "restricted",
                reason: BILLING_REASON,
            }
        };
    }

    // Keep quota menu detection consistent with quota recovery so menus that
    // offer model switching without billing wording still forbid Enter.
    if super::quota_screen::has_quota_menu(plain) {
        return ScreenDecision::DismissOnly {
            reason: QUOTA_DISMISS_REASON,
        };
    }

    if has(TRUST_PHRASES) || has(EXTRA_TRUST_PHRASES) {
        let paths = extract_absolute_paths(&screen.raw_lines);
        if paths.is_empty() {
            return ScreenDecision::Blocked {
                classification: "permission",
                reason: TRUST_UNKNOWN_PATH_REASON,
            };
        }
        let all_allowed = paths
            .iter()
            .all(|candidate| is_within_any_root(candidate, allowed_roots));
        return if all_allowed {
            ScreenDecision::AllowedMenu
        } else {
            ScreenDecision::Blocked {
                classification: "permission",
                reason: TRUST_OUTSIDE_PROJECT_REASON,
            }
        };
    }

    // `select an option` and `press enter` guard first-message typing, not menu
    // navigation; keep every other confirmation phrase fail-closed.
    let confirms = CONFIRM_PHRASES
        .iter()
        .filter(|word| !matches!(**word, "select an option" | "press enter"))
        .any(|word| plain.contains(word));
    if confirms
        || has(EXTRA_AMBIGUOUS_PHRASES)
        || plain.replace("always-approve", "").contains("approve")
    {
        return ScreenDecision::Blocked {
            classification: "permission",
            reason: PERMISSION_REASON,
        };
    }

    if screen.reports_blocked() {
        return ScreenDecision::Blocked {
            classification: "permission",
            reason: PERMISSION_REASON,
        };
    }

    ScreenDecision::AllowedMenu
}

fn extract_absolute_paths(lines: &[String]) -> Vec<String> {
    static WIN_QUOTED_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"["']([A-Za-z]:[\\/][^"'\x00-\x1f]+)["']"#).unwrap());
    static WIN_PATH_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)(?:^|[\s"'(\[])([A-Za-z]:[\\/][^\s"'<>|│┌┐└┘├┤┬┴┼\x00-\x1f]*)"#).unwrap()
    });
    static POSIX_QUOTED_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"["'](/[^"'\x00-\x1f]+)["']"#).unwrap());
    static POSIX_PATH_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?:^|[\s"'(\[])(/[A-Za-z0-9._-]+(?:/[^\s"'<>|│┌┐└┘├┤┬┴┼\x00-\x1f]*)+)"#)
            .unwrap()
    });

    let mut found = Vec::new();
    let mut push = |raw: &str| {
        let trimmed = raw.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']']);
        if !trimmed.is_empty() && !found.iter().any(|existing| existing == trimmed) {
            found.push(trimmed.to_owned());
        }
    };
    for line in lines {
        for cap in WIN_QUOTED_RE.captures_iter(line) {
            push(&cap[1]);
        }
        for cap in WIN_PATH_RE.captures_iter(line) {
            push(&cap[1]);
        }
        for cap in POSIX_QUOTED_RE.captures_iter(line) {
            push(&cap[1]);
        }
        for cap in POSIX_PATH_RE.captures_iter(line) {
            push(&cap[1]);
        }
    }
    found
}

fn is_within_any_root(candidate: &str, roots: &[PathBuf]) -> bool {
    let raw_candidate = Path::new(candidate);
    let normalized_candidate = normalize_path_for_compare(raw_candidate);
    let Some(candidate_parts) = normalized_candidate else {
        return false;
    };
    roots.iter().any(|root| {
        let Some(root_parts) = normalize_path_for_compare(root) else {
            return false;
        };
        candidate_parts.len() >= root_parts.len()
            && candidate_parts
                .iter()
                .zip(root_parts.iter())
                .all(|(left, right)| left == right)
    })
}

/// Both name one folder, not one inside the other. A relative path never does.
pub(super) fn is_same_folder(left: &Path, right: &Path) -> bool {
    left.is_absolute()
        && right.is_absolute()
        && normalize_path_for_compare(left)
            .is_some_and(|parts| Some(parts) == normalize_path_for_compare(right))
}

fn normalize_path_for_compare(path: &Path) -> Option<Vec<String>> {
    let resolved = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = resolved.to_string_lossy();
    let stripped = text.strip_prefix(r"\\?\").unwrap_or(text.as_ref());
    let parsed = Path::new(stripped);
    let mut parts = Vec::new();
    for component in parsed.components() {
        match component {
            Component::ParentDir => return None,
            Component::CurDir => continue,
            Component::Prefix(prefix) => {
                let s = prefix.as_os_str().to_string_lossy();
                parts.push(if cfg!(windows) {
                    s.to_ascii_lowercase()
                } else {
                    s.into_owned()
                });
            }
            Component::RootDir => parts.push("/".to_owned()),
            Component::Normal(name) => {
                let s = name.to_string_lossy();
                parts.push(if cfg!(windows) {
                    s.to_ascii_lowercase()
                } else {
                    s.into_owned()
                });
            }
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts)
    }
}
