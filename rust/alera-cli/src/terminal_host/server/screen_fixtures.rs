//! The screens that real Agent programs drew, as recorded in
//! `first_message_samples`. A version is only named where the recording shows
//! it. All of them were recorded and are judged at 80 by 24 cells. Paths, the
//! account and names in them are made up.
#![cfg(test)]

pub(super) struct ScreenFixture {
    pub(super) name: &'static str,
    pub(super) agent: &'static str,
    /// None where the screen does not say it.
    pub(super) cli_version: Option<&'static str>,
    pub(super) state: &'static str,
    pub(super) bytes: &'static [u8],
}

pub(super) const DIMS: (u16, u16) = (80, 24);

macro_rules! fixture {
    ($name:literal, $agent:literal, $version:expr, $state:expr) => {
        ScreenFixture {
            name: $name,
            agent: $agent,
            cli_version: $version,
            state: $state,
            bytes: include_bytes!(concat!("first_message_samples/", $name, ".ansi")),
        }
    };
}

/// Sorted by name. A new recording has to be added here.
pub(super) const SCREEN_FIXTURES: &[ScreenFixture] = &[
    fixture!(
        "agy-1",
        "agy",
        None,
        r#"Folder trust question, "Yes, I trust this folder" marked"#
    ),
    fixture!(
        "agy-2",
        "agy",
        None,
        "Folder trust question, same bytes as agy-1"
    ),
    fixture!("agy-idle", "agy", Some("1.6.4"), "Idle, empty composer"),
    fixture!(
        "agy-loading",
        "agy",
        Some("1.6.4"),
        "Starting and signing in, not ready"
    ),
    fixture!("agy-theme", "agy", None, "First run: color scheme choice"),
    fixture!(
        "agy-tos",
        "agy",
        None,
        "First run: terms of service and data use"
    ),
    fixture!(
        "claude-idle",
        "claude",
        Some("2.1.358"),
        "Idle, empty composer, after the folder was trusted"
    ),
    fixture!(
        "claude-idle-classic",
        "claude",
        Some("2.1.358"),
        r#"Idle, empty composer, classic renderer, placeholder with "?""#
    ),
    fixture!(
        "claude-loading",
        "claude",
        Some("2.1.358"),
        "Starting, not ready"
    ),
    fixture!(
        "claude-onboarding",
        "claude",
        Some("2.1.358"),
        "First run: text style choice"
    ),
    fixture!(
        "claude-trust",
        "claude",
        None,
        r#"Folder trust question, "No, exit" marked"#
    ),
    fixture!(
        "codex-1",
        "codex",
        Some("0.178.0"),
        "Hooks review question at startup"
    ),
    fixture!(
        "codex-2",
        "codex",
        Some("0.178.0"),
        "Hooks review question, same bytes as codex-1"
    ),
    fixture!(
        "codex-3",
        "codex",
        Some("0.178.0"),
        "Idle, empty composer, after an update notice and a model change"
    ),
    fixture!(
        "codex-new-1",
        "codex",
        Some("0.178.0"),
        "Hooks review question while a new chat loads"
    ),
    fixture!(
        "codex-new-2",
        "codex",
        Some("0.178.0"),
        "Hooks review question, same bytes as codex-new-1"
    ),
    fixture!(
        "copilot-idle",
        "copilot",
        Some("1.0.109"),
        "Idle, empty composer, after the folder was trusted"
    ),
    fixture!(
        "copilot-loading",
        "copilot",
        Some("1.0.109"),
        "Loading hooks, skills and MCP servers, not ready"
    ),
    fixture!(
        "copilot-trust",
        "copilot",
        Some("1.0.109"),
        r#"Folder trust question, "Yes" marked"#
    ),
    fixture!(
        "devin-idle",
        "devin",
        Some("3000.18.13"),
        "Idle, empty composer"
    ),
    fixture!(
        "devin-loading",
        "devin",
        Some("3000.18.13"),
        r#""Starting session", not ready"#
    ),
    fixture!(
        "devin-trust",
        "devin",
        None,
        r#"Folder trust question, "Yes, trust" marked"#
    ),
    fixture!(
        "grok-1",
        "grok",
        Some("1.0.116"),
        "Idle start page, empty composer"
    ),
    fixture!(
        "grok-2",
        "grok",
        Some("1.0.116"),
        "Idle start page, same bytes as grok-1"
    ),
];
