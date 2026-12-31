//! What every screen check says about every recorded screen today, and about
//! the screens in `screen_handwritten`, so that a rewrite of the checks can be
//! compared with it. The snapshot records what the code does, also where that
//! looks wrong.
//!
//! To write it anew, set `ALERA_WRITE_SCREEN_SNAPSHOT=1` and run
//! `cargo test -p alera-cli screen_judgments`.
#![cfg(test)]

use std::fmt::Write as _;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};

use super::agent_key_screen::{classify_screen, render_terminal_screen};
use super::agent_screen::incomplete_paint;
use super::agent_work_screen::shows_work;
use super::first_agent_message::{
    check_idle_prompt, check_idle_prompt_after_agent_error, check_prompt_blockers,
    check_stopped_worker_screen, visible_screen_text,
};
use super::folder_trust_prompt::folder_trust_prompt;
use super::quota_screen::{
    classify_quota_text, inspect_terminal_quota, parse_osc_7501_latest, raw_has_quota_menu,
    render_visible_screen, screen_is_safe_to_resume,
};
use super::screen_fixtures::{DIMS, SCREEN_FIXTURES};
use super::screen_handwritten;
use super::terminal_model_menu_plan::{
    composer_has_user_text, input_wait_reason, screen_block_reason,
};
use super::terminal_model_picker::{menu_is_open, open_picker};

/// `opencode` stands for the Agents without a known idle screen.
const AGENTS: &[&str] = &[
    "agy", "claude", "codex", "copilot", "devin", "grok", "opencode",
];

fn samples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/terminal_host/server/first_message_samples")
}

struct Judged<'a> {
    name: &'a str,
    agent: &'a str,
    cli: &'a str,
    state: &'a str,
    bytes: &'a [u8],
}

fn judge(screen: &Judged<'_>, out: &mut String) {
    let raw = screen.bytes;
    let text = String::from_utf8_lossy(raw);
    let digest = hex::encode(Sha256::digest(raw));
    writeln!(out, "== {}", screen.name).unwrap();
    writeln!(
        out,
        "agent={} cli={} bytes={} sha256={}",
        screen.agent,
        screen.cli,
        raw.len(),
        &digest[..16]
    )
    .unwrap();
    writeln!(out, "state={}", screen.state).unwrap();

    let mut line = |name: &str, value: String| writeln!(out, "  {name}: {value}").unwrap();
    line("incomplete_paint", incomplete_paint(&text).to_string());
    line(
        "check_prompt_blockers",
        format!("{:?}", check_prompt_blockers(&text, DIMS)),
    );
    line(
        "composer_has_user_text",
        format!("{:?}", composer_has_user_text(raw, DIMS)),
    );
    let visible = visible_screen_text(&text, DIMS).map(|plain| {
        let digest = hex::encode(Sha256::digest(plain.as_bytes()));
        digest[..16].to_owned()
    });
    line("visible_screen_text", format!("{visible:?}"));
    line(
        "screen_block_reason",
        format!("{:?}", screen_block_reason(raw, DIMS)),
    );
    line(
        "raw_has_quota_menu",
        raw_has_quota_menu(&text, DIMS).to_string(),
    );
    let plain = render_visible_screen(&text, DIMS).map(|(_, plain)| plain);
    line(
        "classify_quota_text",
        format!("{:?}", plain.as_deref().and_then(classify_quota_text)),
    );
    let now = DateTime::parse_from_rfc3339("2026-12-30T02:15:00+08:00")
        .unwrap()
        .with_timezone(&Utc);
    // Not the time it resets: that depends on the time zone of the computer.
    let quota = inspect_terminal_quota(&text, DIMS, now, None).map(|reading| {
        (
            reading.kind,
            reading.menu_open,
            reading.reset_text,
            reading.reason,
        )
    });
    line("inspect_terminal_quota", format!("{quota:?}"));
    line(
        "screen_is_safe_to_resume",
        screen_is_safe_to_resume(&text, DIMS).to_string(),
    );
    let osc = parse_osc_7501_latest(&text).map(|osc| (osc.state, osc.kind, osc.reason));
    line("parse_osc_7501_latest", format!("{osc:?}"));
    match render_terminal_screen(0, raw, DIMS) {
        Ok(screen) => {
            line("screen_id", screen.screen_id.clone());
            line("osc_status", format!("{:?}", screen.osc_status));
            line("reports_blocked", screen.reports_blocked().to_string());
            line("application_cursor", screen.application_cursor.to_string());
            line(
                "classify_screen",
                format!("{:?}", classify_screen(&screen, &[])),
            );
            line(
                "folder_trust_prompt",
                format!("{:?}", folder_trust_prompt(&screen.raw_lines)),
            );
            line(
                "open_picker",
                format!("{:?}", open_picker(&screen.raw_lines)),
            );
            for agent in AGENTS {
                line(
                    &format!("menu_is_open[{agent}]"),
                    menu_is_open(agent, &screen.raw_lines).to_string(),
                );
            }
        }
        Err(error) => line("render_terminal_screen", error.to_owned()),
    }
    for agent in AGENTS {
        line(
            &format!("check_idle_prompt[{agent}]"),
            format!("{:?}", check_idle_prompt(agent, &text, DIMS)),
        );
        line(
            &format!("check_idle_prompt_after_agent_error[{agent}]"),
            format!(
                "{:?}",
                check_idle_prompt_after_agent_error(agent, &text, DIMS)
            ),
        );
        line(
            &format!("check_stopped_worker_screen[{agent}]"),
            format!("{:?}", check_stopped_worker_screen(agent, &text, DIMS)),
        );
        line(
            &format!("input_wait_reason[{agent}]"),
            format!("{:?}", input_wait_reason(agent, raw, DIMS)),
        );
        line(
            &format!("shows_work[{agent}]"),
            shows_work(agent, raw, DIMS).to_string(),
        );
    }
}

/// Each line that differs, with the screen it belongs to.
fn differences(expected: &str, actual: &str) -> Vec<String> {
    let keyed = |text: &str| {
        let mut screen = String::new();
        let mut lines = Vec::new();
        for line in text.lines() {
            if let Some(name) = line.strip_prefix("== ") {
                screen = name.to_owned();
            }
            lines.push(format!("{screen}: {}", line.trim()));
        }
        lines
    };
    let (expected, actual) = (keyed(expected), keyed(actual));
    let gone = expected.iter().filter(|line| !actual.contains(line));
    let new = actual.iter().filter(|line| !expected.contains(line));
    gone.map(|line| format!("- {line}"))
        .chain(new.map(|line| format!("+ {line}")))
        .collect()
}

#[test]
fn screen_judgments_are_those_of_the_snapshot() {
    let mut actual = String::new();
    for fixture in SCREEN_FIXTURES {
        let recorded = Judged {
            name: fixture.name,
            agent: fixture.agent,
            cli: fixture.cli_version.unwrap_or("unknown"),
            state: fixture.state,
            bytes: fixture.bytes,
        };
        judge(&recorded, &mut actual);
    }
    for screen in screen_handwritten::screens() {
        let written = Judged {
            name: &screen.name,
            agent: screen.agent,
            cli: "none",
            state: "Written by hand, not a recording",
            bytes: &screen.bytes,
        };
        judge(&written, &mut actual);
    }
    let file = samples().join("screen_judgments.snapshot");
    if std::env::var_os("ALERA_WRITE_SCREEN_SNAPSHOT").is_some() {
        std::fs::write(&file, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&file).unwrap_or_else(|error| {
        panic!(
            "{}: {error}. Write it with ALERA_WRITE_SCREEN_SNAPSHOT=1.",
            file.display()
        )
    });
    let expected = expected.replace("\r\n", "\n");
    let found = differences(&expected, &actual);
    assert!(
        expected == actual,
        "{} lines differ:\n{}",
        found.len(),
        found.join("\n")
    );
}

#[test]
fn screen_judgments_cover_every_recording() {
    let mut recorded: Vec<String> = std::fs::read_dir(samples())
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".ansi").map(str::to_owned)
        })
        .collect();
    recorded.sort();
    let listed: Vec<&str> = SCREEN_FIXTURES.iter().map(|fixture| fixture.name).collect();
    assert_eq!(recorded, listed);
}
