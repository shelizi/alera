use super::super::agent_key_screen::render_terminal_screen;
use super::*;

fn read(raw: &[u8]) -> Option<FolderTrustPrompt> {
    let screen = render_terminal_screen(1, raw, (80, 24)).unwrap();
    folder_trust_prompt(&screen.raw_lines)
}

fn rows(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

/// The screen a user saw, with the task above it.
const DEVIN: &str = r"D:\wt> devin --prompt 'Do you trust the authors of this directory?
1 Yes, trust
D:\somewhere\else'
Do you trust the authors of this directory?
For security, devin.exe should not be run in directories with untrusted content.
D:\alera-build\worktrees\mobile-current-check
┃ 1 Yes, trust
  2 No, exit
↑↓ select · ↵ confirm · esc cancel";

#[test]
fn recorded_questions_are_read() {
    let devin = read(include_bytes!("first_message_samples/devin-trust.ansi")).unwrap();
    assert_eq!(devin.agent, "devin");
    assert_eq!(devin.folder, r"C:\work\project");
    assert!(devin.trust_selected);

    // Claude Code begins at the option that leaves.
    let claude = read(include_bytes!("first_message_samples/claude-trust.ansi")).unwrap();
    assert_eq!(claude.agent, "claude");
    assert_eq!(claude.folder, r"C:\work\project");
    assert!(!claude.trust_selected);
    assert_eq!(claude.key_to_trust, "Down");

    for sample in [
        &include_bytes!("first_message_samples/agy-1.ansi")[..],
        include_bytes!("first_message_samples/agy-2.ansi"),
    ] {
        let agy = read(sample).unwrap();
        assert_eq!(agy.agent, "agy");
        assert!(agy.folder.starts_with(r"C:\x"), "{}", agy.folder);
        assert!(agy.trust_selected);
    }
}

#[test]
fn other_recorded_screens_are_no_folder_question() {
    for sample in [
        &include_bytes!("first_message_samples/agy-tos.ansi")[..],
        include_bytes!("first_message_samples/agy-theme.ansi"),
        include_bytes!("first_message_samples/agy-idle.ansi"),
        include_bytes!("first_message_samples/claude-onboarding.ansi"),
        include_bytes!("first_message_samples/claude-idle.ansi"),
        include_bytes!("first_message_samples/codex-1.ansi"),
        include_bytes!("first_message_samples/devin-idle.ansi"),
        // Has more options and a longer text, and is not supported.
        include_bytes!("first_message_samples/copilot-trust.ansi"),
    ] {
        assert_eq!(read(sample), None);
    }
}

#[test]
fn only_the_question_at_the_bottom_counts() {
    let prompt = folder_trust_prompt(&rows(DEVIN)).unwrap();
    assert_eq!(
        prompt.folder,
        r"D:\alera-build\worktrees\mobile-current-check"
    );
    // The question was answered and something else is shown below it.
    assert_eq!(
        folder_trust_prompt(&rows(&format!("{DEVIN}\nLoading"))),
        None
    );
}

#[test]
fn a_wrapped_folder_is_joined_and_a_moved_selection_is_seen() {
    let wrapped = DEVIN.replace("worktrees\\mobile", "worktrees\\\nmobile");
    let prompt = folder_trust_prompt(&rows(&wrapped)).unwrap();
    assert_eq!(
        prompt.folder,
        r"D:\alera-build\worktrees\mobile-current-check"
    );

    let on_no = DEVIN
        .replace("┃ 1 Yes, trust", "  1 Yes, trust")
        .replace("  2 No, exit", "┃ 2 No, exit");
    let prompt = folder_trust_prompt(&rows(&on_no)).unwrap();
    assert!(!prompt.trust_selected);
    assert_eq!(prompt.key_to_trust, "Up");
}

#[test]
fn anything_added_or_missing_makes_it_unknown() {
    for (from, to) in [
        // More than the folder is trusted.
        (
            "1 Yes, trust\n  2",
            "1 Yes, trust and allow all commands\n  2",
        ),
        ("untrusted content.", "untrusted content. Hooks run too."),
        (
            "  2 No, exit",
            "  2 Yes, and trust its MCP servers\n  3 No, exit",
        ),
        // No option, or both, are selected.
        ("┃ 1", "  1"),
        ("  2 No", "┃ 2 No"),
        ("D:\\alera-build\\worktrees\\mobile-current-check\n", ""),
        ("↵ confirm", "↵ approve"),
    ] {
        let changed = DEVIN.replace(from, to);
        assert_ne!(changed, DEVIN, "{from}");
        assert_eq!(folder_trust_prompt(&rows(&changed)), None, "{to}");
    }
}

#[test]
fn only_a_mode_and_model_may_stand_below_the_question() {
    assert!(is_status("accept-edits"));
    assert!(is_status("accept-edits · Gemini Helium · xhigh"));
    assert!(!is_status("Allow all commands"));
    assert!(!is_status("Trust · hooks?"));
}

#[test]
fn agents_without_a_recorded_question_are_not_watched() {
    assert!(asks_in_a_known_way("devin"));
    assert!(!asks_in_a_known_way("codex"));
    assert!(!asks_in_a_known_way("grok"));
}
