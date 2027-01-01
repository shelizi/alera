use super::*;

fn status<'a>(state: AgentPresenceState, prompt: Option<&'a str>) -> WorkerStatus<'a> {
    WorkerStatus {
        session: "s",
        conversation: None,
        state,
        interrupted: false,
        was_busy: false,
        report: None,
        prompt,
        began: false,
        questions: None,
        background: Vec::new(),
        waiting: Vec::new(),
        read_before: Vec::new(),
        failed: false,
        beside: false,
    }
}

#[test]
fn a_prompt_needs_keys_of_the_user_behind_it() {
    let working = AgentPresenceState::Working;
    let mut typing = TerminalTyping::default();
    assert!(typing.of_status(&status(working, Some("go"))).is_none());
    typing.note("s", b"go", false, false);
    assert!(typing.of_status(&status(working, Some("go"))).is_none());
    typing.note("s", b"\r", false, false);
    let typed = typing.of_status(&status(working, Some(" go "))).unwrap();
    assert_eq!(typed.words.as_deref(), Some("go"));
    assert!(typing.of_status(&status(working, Some("go"))).is_none());
}

#[test]
fn only_a_key_that_answers_counts_while_the_agent_asks() {
    let working = AgentPresenceState::Working;
    let mut typing = TerminalTyping::default();
    typing.note("s", b"\x1b[B", false, true);
    assert!(typing.of_status(&status(working, None)).is_none());
    typing.note("s", b"1", false, true);
    let waiting = status(AgentPresenceState::Blocked, None);
    assert!(typing.of_status(&waiting).is_none());
    assert!(typing
        .of_status(&status(working, None))
        .unwrap()
        .words
        .is_none());
}
