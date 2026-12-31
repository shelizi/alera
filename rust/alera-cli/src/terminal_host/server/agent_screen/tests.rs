//! All screens here are written by hand, not recorded.
use super::*;

const DIMS: (u16, u16) = (80, 24);

/// A Claude Code input with `above` two rows over it.
fn claude(above: &str, input: &str, column: usize) -> String {
    let rule = "─".repeat(80);
    format!(
        "\x1b[2J\x1b[H\x1b[4;1H{above}\x1b[6;1H{rule}❯ {input}\x1b[8;1H{rule}  ⏵⏵ auto mode on (shift+tab to cycle)\x1b[7;{column}H"
    )
}

#[test]
fn each_state_has_its_answer() {
    let idle = |raw: &str| idle_prompt("claude", raw, DIMS, false);
    let stopped = |raw: &str| stopped_worker("claude", raw, DIMS);
    let empty = claude("", "", 3);
    assert_eq!(idle(&empty), AgentScreen::EmptyComposer);
    assert_eq!(stopped(&empty), Some(AgentScreen::EmptyComposer));

    let draft = claude("", "half typed", 13);
    assert_eq!(idle(&draft), AgentScreen::Unknown);
    assert_eq!(stopped(&draft), Some(AgentScreen::UserText));

    let working = claude("esc to interrupt", "", 3);
    assert_eq!(idle(&working), AgentScreen::Working);
    assert_eq!(stopped(&working), Some(AgentScreen::Working));

    let asking = claude("Permission required", "", 3);
    assert_eq!(idle(&asking), AgentScreen::Asking(Question::Confirm));

    let quota = "You hit your usage limit\r\n> 1. Upgrade to Pro";
    assert_eq!(idle(quota), AgentScreen::QuotaMenu);
    assert_eq!(blocker("", quota, DIMS), Some(AgentScreen::QuotaMenu));

    assert_eq!(idle("plain output"), AgentScreen::Unknown);
    assert_eq!(
        idle_prompt("claude", &empty, (0, 24), false),
        AgentScreen::Unknown
    );
    assert_eq!(stopped_worker("claude", &empty, (0, 24)), None);
}
