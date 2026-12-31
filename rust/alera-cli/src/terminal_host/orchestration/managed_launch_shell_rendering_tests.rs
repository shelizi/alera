use serde_json::json;

use super::super::agent_startup_command::append_initial_prompt_argument;
use super::super::managed_agent_launch::build_managed_agent_launch;
use super::*;
use alera_core::agent_descriptor::agent_descriptor;

#[test]
fn rendering_quotes_each_token_for_supported_shell_families() {
    let launch = ManagedAgentLaunch {
        executable: "agy".to_string(),
        arguments: vec![
            "--model".to_string(),
            "Gemini 3.5 Flash (High)".to_string(),
            "it's ready".to_string(),
        ],
    };
    assert_eq!(
        render_managed_launch(&launch, "/bin/zsh"),
        "'agy' '--model' 'Gemini 3.5 Flash (High)' 'it'\"'\"'s ready'"
    );
    assert_eq!(
        render_managed_launch(&launch, "pwsh.exe"),
        "'agy' '--model' 'Gemini 3.5 Flash (High)' 'it''s ready'"
    );
    assert_eq!(
        render_managed_launch(&launch, "cmd.exe"),
        "\"agy\" \"--model\" \"Gemini 3.5 Flash (High)\" \"it's ready\""
    );
}

#[test]
fn codex_managed_prompt_follows_the_option_terminator_on_every_shell() {
    let mut launch = build_managed_agent_launch("codex", &json!({"webSearch": true})).unwrap();
    append_initial_prompt_argument(
        agent_descriptor("codex").unwrap(),
        &mut launch.arguments,
        "- Review why it's pending\n- Implement memory",
    );
    assert_eq!(
        render_managed_launch(&launch, "/bin/zsh"),
        "'codex' '--search' '--' '- Review why it'\"'\"'s pending\n- Implement memory'"
    );
    assert_eq!(
        render_managed_launch(&launch, "pwsh.exe"),
        "'codex' '--search' '--' '- Review why it''s pending\n- Implement memory'"
    );
    assert_eq!(
        render_managed_launch(&launch, "cmd.exe"),
        "\"codex\" \"--search\" \"--\" \"- Review why it's pending\n- Implement memory\""
    );
}

#[test]
fn a_long_option_managed_prompt_stays_one_argument_on_every_shell() {
    let mut launch = build_managed_agent_launch("opencode", &json!({"agent": "build"})).unwrap();
    append_initial_prompt_argument(
        agent_descriptor("opencode").unwrap(),
        &mut launch.arguments,
        "- Review why it's pending",
    );
    assert_eq!(
        render_managed_launch(&launch, "/bin/zsh"),
        "'opencode' '--agent' 'build' '--prompt=- Review why it'\"'\"'s pending'"
    );
    assert_eq!(
        render_managed_launch(&launch, "cmd.exe"),
        "\"opencode\" \"--agent\" \"build\" \"--prompt=- Review why it's pending\""
    );
}

#[test]
fn a_managed_amp_launch_keeps_its_prompt_off_the_command_line() {
    let mut launch = build_managed_agent_launch("amp", &json!({"mode": "high"})).unwrap();
    append_initial_prompt_argument(
        agent_descriptor("amp").unwrap(),
        &mut launch.arguments,
        "- Review why it's pending",
    );
    assert_eq!(
        render_managed_launch(&launch, "/bin/zsh"),
        "'amp' '--mode' 'high'"
    );
}

#[test]
fn a_curly_quote_does_not_end_a_powershell_argument() {
    for quote in ['\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'] {
        let launch = ManagedAgentLaunch {
            executable: "codex".into(),
            arguments: vec![format!("Fix it{quote}; Remove-Item x #")],
        };
        assert_eq!(
            render_managed_launch(&launch, "powershell.exe"),
            format!("'codex' 'Fix it{quote}{quote}; Remove-Item x #'")
        );
    }
}

#[test]
fn a_typed_cmd_argument_is_never_expanded_or_left_open() {
    for (value, expected) in [
        ("plain text", r#""plain text""#),
        ("%OS%", r#"""^%"OS"^%"""#),
        ("a %% b", r#""a "^%^%" b""#),
        (r#"say "%Q%""#, r#""say """^%"Q"^%"""""#),
        (r"C:\dir\", r#""C:\dir\\""#),
        (r"a\\", r#""a\\\\""#),
        (r#"a\"b"#, r#""a\\""b""#),
        (r"a\%", r#""a\\"^%"""#),
        ("a!b ^ & | c", r#""a!b ^ & | c""#),
    ] {
        assert_eq!(quote_cmd_prompt_argument(value), expected, "{value}");
    }
}

#[test]
fn a_cmd_launch_written_into_a_script_keeps_the_batch_rule() {
    let launch = ManagedAgentLaunch {
        executable: "amp".to_string(),
        arguments: vec!["50% done".to_string()],
    };
    assert_eq!(
        render_managed_launch_for_script(&launch, "cmd.exe"),
        "\"amp\" \"50% done\""
    );
    assert_eq!(
        render_managed_launch(&launch, "cmd.exe"),
        "\"amp\" \"50\"^%\" done\""
    );
}
