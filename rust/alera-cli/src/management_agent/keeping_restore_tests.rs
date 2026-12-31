//! What the next Host makes of a saved state, decided by what the Agent really
//! has. `keeping_tests` covers the same with a real Worker.
use super::*;

async fn record() -> (tempfile::TempDir, ManagementSessionRecord) {
    let root = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(root.path()).await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    store
        .create_management_session(&id, ManagementProvider::Claude, "Test", true)
        .await
        .unwrap();
    let record = store.management_session(&id).await.unwrap().unwrap();
    (root, record)
}

fn in_phase(phase: Phase) -> State {
    let mut s = State::new(ManagementProvider::Claude);
    s.phase = phase;
    if phase != Phase::Ready {
        s.turn = Some("turn".into());
    }
    s
}

/// The state after another Host took over. `open` is what the Agent has and
/// `asked` what it still wants to know.
fn replaced(
    s: &State,
    record: &ManagementSessionRecord,
    open: (bool, usize),
    asked: &[Value],
    recent: Vec<(u64, Value)>,
) -> State {
    let saved: SavedState = serde_json::from_value(json!(s.save())).unwrap();
    State::restore(saved, record, recent, open, asked)
}

fn held(turn: &str) -> joining::HeldPrompt {
    let text = "later".to_owned();
    joining::HeldPrompt::new(
        turn.into(),
        text.clone(),
        text,
        None,
        None,
        Vec::new(),
        None,
        Value::Null,
    )
}

fn question(id: &str) -> Permission {
    Permission {
        key: id.into(),
        id: json!(id),
        params: json!({}),
        review: json!({}),
        claimed: true,
        since: chrono::Utc::now(),
    }
}

#[tokio::test]
async fn a_turn_the_agent_has_goes_on() {
    let (_root, record) = record().await;
    for (before, after) in [
        (Phase::Queued, Phase::Running),
        (Phase::Running, Phase::Running),
        (Phase::Cancelling, Phase::Cancelling),
    ] {
        let s = in_phase(before);
        let next = replaced(&s, &record, (true, 0), &[], Vec::new());
        assert_eq!(next.phase, after, "{before:?}");
        assert_eq!(next.turn.as_deref(), Some("turn"));
        assert_eq!(next.generation, s.generation);
        assert!(next.events.is_empty());
    }
    let next = replaced(
        &in_phase(Phase::Ready),
        &record,
        (false, 0),
        &[],
        Vec::new(),
    );
    assert_eq!((next.phase, next.turn), (Phase::Ready, None));
}

#[tokio::test]
async fn a_message_the_agent_never_got_is_told_as_lost() {
    let (_root, record) = record().await;
    for before in [Phase::Queued, Phase::Running] {
        let mut s = in_phase(before);
        s.held.push_back(held("held"));
        let mut next = replaced(&s, &record, (false, 0), &[], Vec::new());
        assert_eq!((next.phase, next.turn.as_deref()), (Phase::Ready, None));
        let lost = &next.events.back().unwrap().value;
        assert_eq!(
            (&lost["kind"], &lost["turnId"], &lost["outcome"]),
            (&json!("turnInterrupted"), &json!("turn"), &json!("unknown"))
        );
        // It is saved once the new Host kept its own state.
        assert_eq!(next.kept_cursor, Some(next.cursor - 1));
        // What waited in the Host is sent next, not the lost one again.
        assert_eq!(next.take_next_held().unwrap().turn, "held");
    }
}

#[tokio::test]
async fn only_a_message_that_certainly_did_not_arrive_is_named_for_another_try() {
    let (_root, record) = record().await;
    let asked = || {
        let mut s = in_phase(Phase::Running);
        s.answers = Some("m".into());
        s
    };
    // The Agent has the turn: nothing is sent twice.
    let next = replaced(&asked(), &record, (true, 0), &[], Vec::new());
    assert!(next.unsent.is_empty());
    assert_eq!(next.answers.as_deref(), Some("m"));

    let next = replaced(&asked(), &record, (false, 0), &[], Vec::new());
    assert_eq!(next.unsent, ["m"]);
    assert!(next.answers.is_none());
    let lost = &next.events.back().unwrap().value;
    assert_eq!(
        (&lost["unsent"], &lost["message"]),
        (&json!(true), &json!("m"))
    );

    // One that a turn of the program itself overtook, before it left the Host.
    let mut s = in_phase(Phase::Running);
    let told = json!({"kind":"userPrompt","origin":"room","message":"m"});
    let waiting = joining::Waiting::again("asked".into(), Some("m".into()), told, false);
    s.waiting.push_back(waiting);
    let next = replaced(&s, &record, (true, 0), &[], Vec::new());
    assert_eq!(next.unsent, ["m"]);
    let next = replaced(&s, &record, (true, 1), &[], Vec::new());
    assert!(next.unsent.is_empty());
}

#[tokio::test]
async fn a_turn_that_was_stopped_before_it_left_ends_as_stopped() {
    let (_root, record) = record().await;
    let mut s = in_phase(Phase::Cancelling);
    s.answers = Some("m".into());
    s.held.push_back(held("held"));
    let mut next = replaced(&s, &record, (false, 0), &[], Vec::new());
    assert_eq!((next.phase, next.turn.as_deref()), (Phase::Ready, None));
    let ended = &next.events.back().unwrap().value;
    assert_eq!(
        (&ended["kind"], &ended["turnId"], &ended["stopReason"]),
        (
            &json!("promptFinished"),
            &json!("turn"),
            &json!("cancelled")
        )
    );
    assert!(ended["unsent"].is_null());
    assert!(next.unsent.is_empty() && next.answers.is_none());
    assert_eq!(next.take_next_held().unwrap().turn, "held");
}

#[tokio::test]
async fn a_stopped_message_that_waited_is_not_named_for_another_try() {
    let (_root, record) = record().await;
    let told = json!({"kind":"userPrompt","origin":"room","message":"m"});
    // One that had begun a turn, and one that never did.
    for told in [told, Value::Null] {
        let mut s = in_phase(Phase::Running);
        let mut waiting = joining::Waiting::again("asked".into(), Some("m".into()), told, false);
        waiting.cancelled = true;
        s.waiting.push_back(waiting);
        let next = replaced(&s, &record, (true, 0), &[], Vec::new());
        assert!(next.waiting.is_empty() && next.unsent.is_empty());
        assert_eq!(next.stopped, ["m"]);
        // One the Agent has is stopped by it.
        let next = replaced(&s, &record, (true, 1), &[], Vec::new());
        assert!(next.stopped.is_empty() && next.waiting[0].cancelled);
    }
}

#[tokio::test]
async fn only_what_the_agent_still_has_stays_open() {
    let (_root, record) = record().await;
    let mut s = in_phase(Phase::Running);
    for turn in ["one", "two"] {
        let waiting = joining::Waiting::again(turn.into(), None, Value::Null, false);
        s.waiting.push_back(waiting);
    }
    s.pending.push(question("open"));
    s.pending.push(question("settled"));
    s.config_change_pending = true;
    s.stop_now = true;
    let next = replaced(&s, &record, (true, 1), &[json!("open")], Vec::new());
    let waiting: Vec<_> = next.waiting.iter().map(|w| w.turn.as_str()).collect();
    assert_eq!(waiting, ["one"]);
    let asked: Vec<_> = next
        .pending
        .iter()
        .map(|p| (p.key.as_str(), p.claimed))
        .collect();
    // The answer may not have left, so it can be given again.
    assert_eq!(asked, [("open", false)]);
    assert!(!next.config_change_pending && !next.stop_now);
    assert_eq!(
        next.config_change_error.as_deref(),
        Some("Configuration change outcome is unknown.")
    );
}

#[tokio::test]
async fn events_keep_their_numbers() {
    let (_root, record) = record().await;
    let mut s = in_phase(Phase::Ready);
    for text in ["one", "two", "three"] {
        s.push(json!({"kind":"userPrompt","text":text}));
    }
    // The last Host saved one more than it had written down as saved.
    s.saved_cursor = 1;
    let recent = s.events.iter().take(2);
    let recent = recent.map(|e| (e.cursor, e.value.clone())).collect();
    let next = replaced(&s, &record, (false, 0), &[], recent);
    let events: Vec<_> = next
        .events
        .iter()
        .map(|e| (e.cursor, e.value["text"].as_str().unwrap()))
        .collect();
    assert_eq!(events, [(1, "one"), (2, "two"), (3, "three")]);
    assert_eq!((next.saved_cursor, next.cursor), (2, 3));
    assert_eq!(next.kept_cursor, Some(3));
}

#[tokio::test]
async fn an_approved_action_is_never_done_again() {
    let (_root, record) = record().await;
    let mut s = in_phase(Phase::Running);
    let settings = || ManagementAction::Settings {
        changes: Vec::new(),
    };
    let approved = s.actions.propose("turn", settings()).unwrap();
    let approved = approved["actionId"].as_str().unwrap().to_owned();
    s.actions.decide(&approved, "turn", true).unwrap();
    let open = s.actions.propose("other", settings()).unwrap();
    let open = open["actionId"].as_str().unwrap().to_owned();
    let next = replaced(&s, &record, (true, 0), &[], Vec::new());
    let status = |id: &str| next.actions.status(id).unwrap()["status"].clone();
    assert_eq!(status(&approved), "uncertain");
    assert_eq!(status(&open), "pendingApproval");
}
