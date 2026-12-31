//! Screens written by hand for the judgment snapshot. None of them is a
//! recording: no Agent program drew them like this. Most are a recorded idle
//! screen with something written over it, so that the checks have drafts, work,
//! questions and quota menus to judge, which were never recorded.
#![cfg(test)]

use super::screen_fixtures::SCREEN_FIXTURES;

pub(super) struct HandwrittenScreen {
    pub(super) name: String,
    pub(super) agent: &'static str,
    pub(super) bytes: Vec<u8>,
}

const IDLE: &[&str] = &[
    "agy-idle",
    "claude-idle",
    "claude-idle-classic",
    "codex-3",
    "copilot-idle",
    "devin-idle",
    "grok-1",
];

/// `ESC 7` and `ESC 8` keep the cursor where the recording left it. Moves
/// with `A` and `B` are counted from the row of the cursor.
const OVERLAYS: &[(&str, &str)] = &[
    (
        "question-last-row",
        "\x1b7\x1b[24;1HChoose an account?\x1b8",
    ),
    ("working-last-row", "\x1b7\x1b[24;1H  esc to interrupt\x1b8"),
    ("trust-words", "\x1b7\x1b[24;1HTrust this folder?\x1b8"),
    (
        "sign-in-words",
        "\x1b7\x1b[24;1HPlease sign in to continue\x1b8",
    ),
    (
        "confirm-words",
        "\x1b7\x1b[24;1HDo you want to proceed?\x1b8",
    ),
    (
        "working-above",
        "\x1b7\x1b[2A\r\x1b[2Kesc to interrupt\x1b8",
    ),
    (
        "menu-above",
        "\x1b7\x1b[2A\r\x1b[2KPermission required\x1b8",
    ),
    (
        "working-below",
        "\x1b7\x1b[2B\r\x1b[2Kesc to interrupt\x1b8",
    ),
    (
        "quota-menu",
        "\x1b7\x1b[1;1HYou hit your usage limit\x1b[2;1H> 1. Upgrade to Pro\x1b8",
    ),
    ("cursor-hidden", "\x1b[?25l"),
    ("open-paint", "\x1b[?2026h"),
    ("cut-sequence", "\x1b[12;"),
    (
        "status-blocked",
        "\x1b]7501;state=blocked:kind=permission\x07",
    ),
    ("status-error", "\x1b]7501;state=error\x07"),
    ("status-working", "\x1b]7501;state=working\x07"),
    ("left-alt-screen", "\x1b[?1049l"),
    ("paste-off", "\x1b[?2004l"),
    ("cleared", "\x1b[2J"),
];

/// Whole screens, for the work and input checks.
const ALONE: &[(&str, &str, &str)] = &[
    (
        "codex-working",
        "codex",
        "\x1b[2J\x1b[H• Working (3s • esc to interrupt)\r\n\r\n› Ask Codex to do anything\r\n\r\n  ? for shortcuts\x1b[3;3H",
    ),
    (
        "codex-choice",
        "codex",
        "\x1b[2J\x1b[H• Working (3s • esc to interrupt)\r\n› 1. Yes, proceed\r\n  2. No",
    ),
    (
        "claude-working",
        "claude",
        "\x1b[2J\x1b[H✶ Mulling… (47s)\r\n\r\n────────────────────────────────\r\n❯ \r\n────────────────────────────────\r\n  ⏵⏵ auto mode on (shift+tab to cycle) · esc to interrupt\x1b[4;3H",
    ),
    (
        "box-empty",
        "grok",
        "\x1b[2J\x1b[10;5H│ >                     │\x1b[10;9H",
    ),
    (
        "box-draft",
        "grok",
        "\x1b[2J\x1b[10;5H│ > half typed          │\x1b[10;9H",
    ),
];

pub(super) fn screens() -> Vec<HandwrittenScreen> {
    let mut screens = Vec::new();
    for name in IDLE {
        let idle = SCREEN_FIXTURES
            .iter()
            .find(|fixture| fixture.name == *name)
            .expect("the recording is listed");
        // The box of Grok wraps at this size, so its text is placed inside it.
        let draft = match idle.agent {
            "grok" => "\x1b[m\x1b[16;68Hhalf typed\x1b[20;17H",
            _ => "\x1b[mhalf typed",
        };
        for (overlay, bytes) in OVERLAYS.iter().copied().chain([("draft", draft)]) {
            screens.push(HandwrittenScreen {
                name: format!("handwritten {name} {overlay}"),
                agent: idle.agent,
                bytes: [idle.bytes, bytes.as_bytes()].concat(),
            });
        }
    }
    for (name, agent, bytes) in ALONE {
        screens.push(HandwrittenScreen {
            name: format!("handwritten {name}"),
            agent,
            bytes: bytes.as_bytes().to_vec(),
        });
    }
    screens
}
