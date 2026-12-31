//! Safe delivery of orchestration prompts into agent terminals.
//!
//! Multiline preambles and banners with control characters corrupt interactive
//! shells when typed as raw keystrokes: readline/zle treat embedded LFs as
//! accept-line, and ESC sequences can reconfigure the TUI. Wrap the payload in
//! bracketed-paste markers, render terminal controls as inert text, and let the
//! caller fire a deferred Enter after the paste is rendered.

/// Bracketed paste start (DECSET 2004 content).
pub const BRACKETED_PASTE_START: &[u8] = b"\x1b[200~";
/// Bracketed paste end.
pub const BRACKETED_PASTE_END: &[u8] = b"\x1b[201~";
/// Submit after paste (carriage return, not LF).
pub const AGENT_PROMPT_SUBMIT: &[u8] = b"\r";

/// Interactive shells known to enable bracketed paste for their line editor.
pub fn shell_supports_bracketed_paste(shell: &str) -> bool {
    let executable = shell
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(executable.as_str(), "bash" | "zsh" | "fish")
}

fn is_terminal_control(code_point: u32) -> bool {
    code_point <= 0x1f || code_point == 0x7f || (0x80..=0x9f).contains(&code_point)
}

/// Multiline, control-heavy, and long startup commands need paste delivery.
pub fn should_use_bracketed_paste_for_startup(command: &str) -> bool {
    command
        .chars()
        .any(|character| is_terminal_control(character as u32))
        || command.len() > 512
}

/// Preserve printable text, LF, and tab while rendering C0, DEL, and C1
/// terminal controls as inert ASCII markers.
pub fn sanitize_agent_prompt_text(text: &str) -> String {
    let mut sanitized = String::with_capacity(text.len());
    for character in text.chars() {
        let code_point = character as u32;
        if matches!(character, '\n' | '\t') {
            sanitized.push(character);
        } else if is_terminal_control(code_point) {
            sanitized.push_str(&format!("<0x{code_point:02X}>"));
        } else {
            sanitized.push(character);
        }
    }
    sanitized
}

/// Build bracketed-paste payload for an agent prompt (no trailing submit).
pub fn build_agent_prompt_paste_bytes(prompt: &str) -> Vec<u8> {
    let normalized = prompt.replace("\r\n", "\n");
    let sanitized = sanitize_agent_prompt_text(&normalized);
    let mut bytes = Vec::with_capacity(
        BRACKETED_PASTE_START.len() + sanitized.len() + BRACKETED_PASTE_END.len(),
    );
    bytes.extend_from_slice(BRACKETED_PASTE_START);
    bytes.extend_from_slice(sanitized.as_bytes());
    bytes.extend_from_slice(BRACKETED_PASTE_END);
    bytes
}

/// Stands for a line break where the line has to stay one line. An Agent reads
/// it as a new line, and no shell gives it a meaning.
const PLAIN_LINE_BREAK: &str = " \u{23CE} ";

/// Build shell-neutral startup input without executable terminal controls.
///
/// A typed line cannot carry a line break: cmd.exe ends the command at the first
/// one, a `.cmd` shim drops what follows it, and a Tab completes a file name. So
/// only a shell that takes a paste gets the text as it is.
pub fn build_plain_startup_command_bytes(command: &str) -> Vec<u8> {
    let single_line = sanitize_agent_prompt_text(&command.replace("\r\n", "\n"))
        .replace('\n', PLAIN_LINE_BREAK)
        .replace('\t', "    ");
    format!("{single_line}\r").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::super::agent_profile_launch_snapshot::AgentInitialDeliveryMechanismV1;
    use super::super::agent_startup_command::command_with_initial_prompt_for;
    use super::*;

    #[test]
    fn sanitizer_preserves_text_and_supported_whitespace() {
        assert_eq!(
            sanitize_agent_prompt_text("plain λ\n\ttext"),
            "plain λ\n\ttext"
        );
    }

    #[test]
    fn sanitizer_renders_every_unsafe_terminal_control() {
        for code_point in (0u8..=0x1f).chain(std::iter::once(0x7f)) {
            let input = String::from_utf8(vec![b'a', code_point, b'b']).unwrap();
            let sanitized = sanitize_agent_prompt_text(&input);
            if matches!(code_point, b'\n' | b'\t') {
                assert_eq!(sanitized.as_bytes(), input.as_bytes());
            } else {
                assert_eq!(sanitized, format!("a<0x{code_point:02X}>b"));
            }
        }
    }

    #[test]
    fn sanitizer_renders_c1_controls_and_preserves_cjk_and_emoji() {
        for code_point in 0x80u32..=0x9f {
            let ch = char::from_u32(code_point).unwrap();
            let input = format!("中{ch}🚀");
            assert_eq!(
                sanitize_agent_prompt_text(&input),
                format!("中<0x{code_point:02X}>🚀")
            );
            assert!(should_use_bracketed_paste_for_startup(&input));
        }
        let sample = "中文測試 🚀✅\n\t下一行";
        assert_eq!(sanitize_agent_prompt_text(sample), sample);
        let spoof = build_agent_prompt_paste_bytes("前文\u{009B}201~後文🚀");
        let inner = &spoof[BRACKETED_PASTE_START.len()..spoof.len() - BRACKETED_PASTE_END.len()];
        assert_eq!(std::str::from_utf8(inner).unwrap(), "前文<0x9B>201~後文🚀");
        assert_eq!(
            build_plain_startup_command_bytes("中文\u{009D}標題🚀"),
            "中文<0x9D>標題🚀\r".as_bytes()
        );
    }

    #[test]
    fn paste_wraps_sanitized_prompt() {
        let paste = build_agent_prompt_paste_bytes("- Review memory\n- Implement it");
        assert!(paste.starts_with(BRACKETED_PASTE_START));
        assert!(paste.ends_with(BRACKETED_PASTE_END));
        let inner = &paste[BRACKETED_PASTE_START.len()..paste.len() - BRACKETED_PASTE_END.len()];
        assert_eq!(inner, b"- Review memory\n- Implement it");
    }

    #[test]
    fn paste_sanitizes_esc_inside() {
        let paste = build_agent_prompt_paste_bytes("x\x1by");
        let as_str = String::from_utf8_lossy(&paste);
        assert!(as_str.contains("<0x1B>"));
        let inner = &paste[BRACKETED_PASTE_START.len()..paste.len() - BRACKETED_PASTE_END.len()];
        assert!(!inner.contains(&0x1b));
    }

    #[test]
    fn paste_normalizes_crlf_but_sanitizes_isolated_carriage_returns() {
        let crlf = build_agent_prompt_paste_bytes("hello\r\nworld");
        let crlf_inner = &crlf[BRACKETED_PASTE_START.len()..crlf.len() - BRACKETED_PASTE_END.len()];
        assert_eq!(crlf_inner, b"hello\nworld");

        let isolated = String::from_utf8(build_agent_prompt_paste_bytes("hello\rworld")).unwrap();
        assert!(isolated.contains("hello<0x0D>world"));
    }

    #[test]
    fn startup_delivery_matches_shell_capabilities_and_sanitizes_plain_input() {
        assert!(shell_supports_bracketed_paste("/bin/zsh"));
        assert!(shell_supports_bracketed_paste(r"C:\tools\fish"));
        assert!(!shell_supports_bracketed_paste("pwsh"));
        assert!(should_use_bracketed_paste_for_startup("line one\nline two"));
        assert!(should_use_bracketed_paste_for_startup(&"x".repeat(513)));
        assert!(!should_use_bracketed_paste_for_startup("codex"));
        assert_eq!(
            build_plain_startup_command_bytes("hello\x1b\nworld"),
            "hello<0x1B> \u{23CE} world\r".as_bytes()
        );
    }

    const HARD_PROMPT: &str =
        "- Fix \"a\" & 'b'\r\n\n\t`whoami` $(rm -rf x) $HOME\n中文\u{3}\u{1b}\rcalc";

    fn launch_line(shell: &str) -> String {
        command_with_initial_prompt_for(
            &AgentInitialDeliveryMechanismV1::PositionalAfterTerminator,
            "codex",
            HARD_PROMPT,
            shell,
        )
    }

    #[test]
    fn a_typed_launch_line_has_no_control_but_its_enter() {
        for shell in ["cmd.exe", "pwsh.exe", "/bin/sh"] {
            let bytes = build_plain_startup_command_bytes(&launch_line(shell));
            let text = String::from_utf8(bytes).unwrap();
            let line = text.strip_suffix('\r').unwrap();
            assert!(!line.chars().any(char::is_control), "{shell}: {line:?}");
            assert!(!line.contains("<LF>") && !line.contains("<TAB>"), "{shell}");
            // Both line breaks, the Tab and every printable character stay.
            assert!(
                line.contains(" \u{23CE}  \u{23CE}     `whoami` $(rm -rf x) $HOME \u{23CE} "),
                "{shell}: {line:?}"
            );
            assert!(
                line.contains("中文<0x03><0x1B><0x0D>calc"),
                "{shell}: {line:?}"
            );
        }
    }

    #[test]
    fn the_quoting_of_each_shell_survives_the_single_line() {
        for (shell, start) in [
            ("cmd.exe", "codex -- \"- Fix \"\"a\"\" & 'b' \u{23CE} "),
            ("pwsh.exe", "codex -- '- Fix \"a\" & ''b'' \u{23CE} "),
            (
                "/bin/sh",
                "codex -- '- Fix \"a\" & '\"'\"'b'\"'\"' \u{23CE} ",
            ),
        ] {
            let text = String::from_utf8(build_plain_startup_command_bytes(&launch_line(shell)));
            assert!(text.unwrap().starts_with(start), "{shell}");
        }
    }

    #[test]
    fn a_pasted_launch_line_keeps_its_line_breaks_and_tabs() {
        let paste = build_agent_prompt_paste_bytes(&launch_line("/bin/bash"));
        let text = String::from_utf8(paste).unwrap();
        assert!(text.contains("\n\n\t`whoami` $(rm -rf x) $HOME\n中文<0x03><0x1B><0x0D>calc"));
    }
}
