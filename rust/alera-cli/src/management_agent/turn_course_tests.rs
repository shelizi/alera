use super::super::*;
use super::{is_for_room, stays_in_chat};

fn idle() -> State {
    let mut s = State::new(ManagementProvider::Claude);
    s.connection = Some(ManagementConnection::Native);
    s.echoes = true;
    s.phase = Phase::Ready;
    s
}

fn held(turn: &str, message: Option<&str>) -> joining::HeldPrompt {
    let text = "later".to_owned();
    joining::HeldPrompt::new(
        turn.into(),
        text.clone(),
        text,
        message.map(|_| "room"),
        message,
        Vec::new(),
        None,
        Value::Null,
    )
}

fn waiting(turn: &str, alone: bool) -> joining::Waiting {
    let told = json!({"kind":"userPrompt","turnId":turn,"text":"/x","origin":"room","message":"m"});
    joining::Waiting::again(turn.into(), Some("m".into()), told, alone)
}

fn said(s: &State, kind: &str) -> usize {
    let events = s.events.iter();
    events.filter(|event| event.value["kind"] == kind).count()
}

/// What the chat was told, and whether it left work in the background.
fn talked(s: &mut State, origin: Option<&str>, task: &str) {
    let mut event = json!({"kind":"userPrompt","turnId":"before","text":"Look"});
    if let Some(origin) = origin {
        event["origin"] = json!(origin);
    }
    s.phase = Phase::Running;
    s.turn = Some("before".into());
    s.push(event);
    s.heard_about_own_turns(&json!({"state":"left","task":task}));
    s.finish_turn();
}

#[test]
fn a_message_that_was_held_is_asked_of_the_agent() {
    let mut s = idle();
    s.held.push_back(held("next", Some("m")));
    assert!(s.take_next_held().is_some());
    assert_eq!(s.phase, Phase::Queued);
    assert_eq!(
        (s.turn.as_deref(), s.answers.as_deref(), s.alone),
        (Some("next"), Some("m"), false)
    );
    assert_eq!(s.began.as_ref().unwrap()["turnId"], "next");
    assert!(s.turn_started.is_some());

    // One the user wrote answers nothing of the group chat.
    let mut s = idle();
    s.held.push_back(held("own", None));
    s.take_next_held();
    assert!(s.answers.is_none());
    assert!(!is_for_room(s.began.as_ref().unwrap()));
}

#[test]
fn a_waiting_message_runs_at_once_and_a_command_takes_no_other() {
    for alone in [true, false] {
        let mut s = idle();
        s.waiting.push_back(waiting("next", alone));
        s.next_turn();
        assert_eq!(s.phase, Phase::Running);
        assert_eq!((s.answers.as_deref(), s.alone), (Some("m"), alone));
        assert_eq!(s.takes_more(), !alone);
        assert!(!s.stop_now);
    }
    let mut s = idle();
    let mut stopped = waiting("next", false);
    stopped.cancelled = true;
    s.waiting.push_back(stopped);
    s.next_turn();
    assert_eq!((s.phase, s.stop_now), (Phase::Cancelling, true));
}

#[test]
fn a_turn_of_the_program_belongs_to_whoever_left_the_work() {
    for (origin, private) in [(None, true), (Some("room"), false), (Some("wake"), false)] {
        let mut s = idle();
        talked(&mut s, origin, "t");
        s.heard_about_own_turns(&json!({"state":"back","task":"t"}));
        s.begin_own_turn();
        assert_eq!(s.phase, Phase::Running);
        assert!(s.answers.is_none() && !s.alone);
        let began = s.began.clone().unwrap();
        assert_eq!(
            (&began["origin"], &began["background"]),
            (&json!("wake"), &json!(true))
        );
        assert_eq!(began["private"] == true, private);
        assert_eq!(is_for_room(&began), !private);
        assert_eq!(stays_in_chat(&began), private);
    }
    // Work nobody saw leave is posted, so no result gets lost.
    let mut s = idle();
    s.begin_own_turn();
    assert!(is_for_room(s.began.as_ref().unwrap()));
}

#[test]
fn a_stopped_message_that_a_turn_of_the_program_overtakes_stays_stopped() {
    let mut s = idle();
    s.phase = Phase::Running;
    s.turn = Some("asked".into());
    s.answers = Some("m".into());
    s.stop_turn();
    s.begin_own_turn();
    assert_eq!(s.phase, Phase::Running);
    assert!(s.answers.is_none());
    assert!(s.is_postponed("asked"));
    assert!(s.waiting[0].cancelled);
    assert_eq!(s.waiting[0].message, "m");
}

#[test]
fn no_turn_leaves_an_old_proposal_to_be_approved() {
    let proposing = || {
        let mut s = idle();
        let settings = ManagementAction::Settings {
            changes: Vec::new(),
        };
        let proposal = s.actions.propose("before", settings).unwrap();
        (s, proposal["actionId"].as_str().unwrap().to_owned())
    };
    let status = |s: &State, id: &str| s.actions.status(id).unwrap()["status"].clone();
    for start in ["asked", "waited", "own"] {
        let (mut s, id) = proposing();
        assert_eq!(status(&s, &id), "pendingApproval");
        match start {
            "asked" => {
                s.held.push_back(held("next", None));
                s.take_next_held();
            }
            "waited" => {
                s.waiting.push_back(waiting("next", false));
                s.next_turn();
            }
            _ => s.begin_own_turn(),
        }
        assert_eq!(status(&s, &id), "expired", "{start}");
        let turn = s.turn.clone().unwrap();
        // Neither as part of the new turn nor of the one that made it.
        for turn in [turn.as_str(), "before"] {
            assert!(s.actions.decide(&id, turn, true).is_err(), "{start}");
        }
    }
}

#[test]
fn a_program_that_is_closing_begins_nothing() {
    let mut s = idle();
    s.phase = Phase::Stopping;
    s.begin_own_turn();
    assert!(s.turn.is_none() && s.events.is_empty());
}

#[test]
fn a_turn_that_cannot_end_by_itself_is_told_once() {
    let mut s = idle();
    s.phase = Phase::Running;
    s.turn = Some("asked".into());
    s.abandon_turn();
    s.abandon_turn();
    s.lose_turn();
    assert_eq!(said(&s, "turnInterrupted"), 1);
    assert!(s.turn.is_none());
    // The one who closes the program says what phase follows.
    assert_eq!(s.phase, Phase::Running);

    let mut s = idle();
    s.phase = Phase::Starting;
    s.turn = Some("asked".into());
    s.lose_turn();
    assert_eq!((s.phase, said(&s, "turnInterrupted")), (Phase::Ready, 1));
    assert!(s.turn.is_none());
}
