//! What a request from outside does to the state, and what leaves for the
//! Agent. A request that cannot leave must change nothing.
use super::*;

/// A conversation whose Agent is the returned queue.
fn conversation(
    phase: Phase,
    room: usize,
) -> (ManagementAgent, Shared, String, mpsc::Receiver<Command>) {
    let mut initial = State::new(ManagementProvider::Claude);
    initial.connection = Some(ManagementConnection::Native);
    initial.phase = phase;
    if matches!(phase, Phase::Queued | Phase::Running | Phase::Cancelling) {
        initial.turn = Some("turn".into());
    }
    initial.mcp_token = Some(zeroize::Zeroizing::new("a".repeat(64)));
    let generation = initial.generation.clone();
    let shared = Arc::new(Mutex::new(initial));
    let (commands, sent) = mpsc::channel(room);
    let run = Run {
        shared: shared.clone(),
        commands,
        task: tokio::spawn(std::future::pending()),
        persistence: None,
    };
    let agent = ManagementAgent {
        run: Some(run),
        ..Default::default()
    };
    (agent, shared, generation, sent)
}

/// Leaves no room for another command in a queue of one.
fn fill(agent: &ManagementAgent) {
    let run = agent.run.as_ref().unwrap();
    run.commands.try_send(Command::Stop).unwrap();
}

fn question(s: &mut State) {
    let params = json!({"toolCall":{"toolCallId":"call","title":"Run it","rawInput":{}},
        "options":[{"optionId":"yes","name":"Allow","kind":"allow_once"}]});
    let review = s.tool_reviews.review(&params);
    s.pending.push(Permission {
        key: "key".into(),
        id: json!("question"),
        params,
        review,
        claimed: false,
        since: chrono::Utc::now(),
    });
}

fn settings() -> ManagementAction {
    ManagementAction::Settings {
        changes: Vec::new(),
    }
}

fn model_choice() -> ManagementConfigOption {
    serde_json::from_value(json!({"id":"model","name":"Model","category":"model",
        "currentValue":"a","options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]}))
    .unwrap()
}

fn texts(shared: &Shared) -> Vec<String> {
    let s = state(shared);
    let prompts = s.events.iter().filter(|e| e.value["kind"] == "userPrompt");
    prompts
        .map(|e| e.value["text"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[tokio::test]
async fn a_request_that_cannot_leave_changes_nothing() {
    let (agent, shared, generation, _sent) = conversation(Phase::Ready, 1);
    state(&shared).config_options = vec![model_choice()];
    fill(&agent);
    assert_eq!(
        agent.prompt(&generation, "hello".into()),
        Err(ManagerError::Queue)
    );
    assert_eq!(
        agent.set_config_option(&generation, "model", "b"),
        Err(ManagerError::Queue)
    );
    {
        let s = state(&shared);
        assert_eq!(
            (s.phase, s.turn.as_deref(), s.cursor),
            (Phase::Ready, None, 0)
        );
        assert!(!s.config_change_pending);
    }

    let (agent, shared, generation, _sent) = conversation(Phase::Running, 1);
    question(&mut state(&shared));
    fill(&agent);
    assert_eq!(agent.cancel(&generation, "turn"), Err(ManagerError::Queue));
    assert_eq!(
        agent.permission(&generation, "turn", "key", Some("yes".into())),
        Err(ManagerError::Queue)
    );
    assert_eq!(
        agent.tell_meanwhile(&generation, "more".into(), Vec::new(), None),
        Err(ManagerError::Queue)
    );
    let s = state(&shared);
    assert_eq!(s.phase, Phase::Running);
    assert!(!s.pending[0].claimed);
    assert!(s.waiting.is_empty());
}

#[tokio::test]
async fn what_a_message_meets_depends_on_the_phase() {
    for (phase, held) in [
        (Phase::Starting, false),
        (Phase::Queued, true),
        (Phase::Running, true),
        (Phase::Cancelling, true),
        (Phase::Stopping, false),
        (Phase::Stopped, false),
        (Phase::Failed, false),
    ] {
        let (agent, shared, generation, mut sent) = conversation(phase, 4);
        let reply = agent.prompt(&generation, "hello".into());
        if held {
            assert_eq!(reply.unwrap()["queued"], true, "{phase:?}");
        } else {
            assert_eq!(reply, Err(ManagerError::State), "{phase:?}");
        }
        assert_eq!(state(&shared).held.len(), usize::from(held), "{phase:?}");
        assert_eq!(state(&shared).phase, phase);
        assert!(sent.try_recv().is_err(), "{phase:?}");
    }

    let (agent, shared, generation, mut sent) = conversation(Phase::Ready, 4);
    let reply = agent.prompt(&generation, "hello".into()).unwrap();
    assert!(reply["queued"].is_null());
    assert_eq!(state(&shared).phase, Phase::Queued);
    assert_eq!(state(&shared).turn.as_deref(), reply["turnId"].as_str());
    assert!(matches!(sent.try_recv(), Ok(Command::Prompt { text, .. }) if text == "hello"));
}

#[tokio::test]
async fn a_change_of_the_model_holds_messages_back() {
    let (agent, shared, generation, mut sent) = conversation(Phase::Ready, 4);
    state(&shared).config_options = vec![model_choice()];
    assert_eq!(
        agent.set_config_option(&generation, "model", "c"),
        Err(ManagerError::Input)
    );
    agent.set_config_option(&generation, "model", "b").unwrap();
    assert!(matches!(
        sent.try_recv(),
        Ok(Command::SetConfigOption { .. })
    ));
    assert_eq!(
        agent.set_config_option(&generation, "model", "a"),
        Err(ManagerError::State)
    );
    let reply = agent.prompt(&generation, "hello".into()).unwrap();
    assert_eq!(reply["queued"], true);
    assert!(state(&shared).take_next_held().is_none());
    state(&shared).config_change_pending = false;
    assert!(state(&shared).take_next_held().is_some());
    assert_eq!(state(&shared).phase, Phase::Queued);
}

#[tokio::test]
async fn the_host_holds_a_bounded_number_of_messages() {
    let (agent, shared, generation, _sent) = conversation(Phase::Running, 4);
    for _ in 0..joining::MAX_HELD {
        agent.prompt(&generation, "later".into()).unwrap();
    }
    assert_eq!(
        agent.prompt(&generation, "too many".into()),
        Err(ManagerError::Queue)
    );
    assert_eq!(state(&shared).held.len(), joining::MAX_HELD);
}

#[test]
fn a_message_that_cannot_join_says_why() {
    let mut s = State::new(ManagementProvider::Claude);
    let why = |s: &State| s.takes_none().unwrap_or("-").to_owned();
    assert!(why(&s).contains("still starting"));
    s.phase = Phase::Ready;
    assert_eq!(why(&s), "-");
    s.phase = Phase::Cancelling;
    assert!(why(&s).contains("being stopped"));
    s.phase = Phase::Running;
    s.turn = Some("turn".into());
    assert!(why(&s).contains("takes no message while it works"));
    s.connection = Some(ManagementConnection::Native);
    assert_eq!(why(&s), "-");
    assert!(s.takes_more());
    s.alone = true;
    assert!(why(&s).contains("runs a command"));
    s.alone = false;
    s.config_change_pending = true;
    assert!(why(&s).contains("configuration change"));
    s.config_change_pending = false;

    // Such an Agent takes a message, but not while it asks something.
    s.connection = None;
    s.steering = Steering::Prompt;
    assert_eq!(why(&s), "-");
    question(&mut s);
    assert!(why(&s).contains("waits for an answer"));
    assert!(!s.takes_more());
}

#[tokio::test]
async fn a_stop_is_sent_once_and_takes_the_open_proposals_with_it() {
    for phase in [Phase::Queued, Phase::Running] {
        let (agent, shared, generation, mut sent) = conversation(phase, 4);
        let proposal = state(&shared).actions.propose("turn", settings()).unwrap();
        let id = proposal["actionId"].as_str().unwrap();
        assert_eq!(agent.cancel(&generation, "other"), Err(ManagerError::Stale));
        agent.cancel(&generation, "turn").unwrap();
        agent.cancel(&generation, "turn").unwrap();
        assert!(matches!(sent.try_recv(), Ok(Command::Cancel { turn }) if turn == "turn"));
        assert!(sent.try_recv().is_err());
        assert_eq!(state(&shared).phase, Phase::Cancelling);
        assert_eq!(state(&shared).turn.as_deref(), Some("turn"));
        assert_eq!(
            agent.action_status(&generation, id).unwrap()["status"],
            "expired"
        );
    }
    let (agent, _shared, generation, _sent) = conversation(Phase::Ready, 4);
    assert_eq!(agent.cancel(&generation, "turn"), Err(ManagerError::Stale));
}

#[tokio::test]
async fn a_waiting_message_is_stopped_without_stopping_the_turn() {
    let (agent, shared, generation, mut sent) = conversation(Phase::Running, 4);
    let reply = agent
        .tell_meanwhile(&generation, "more".into(), Vec::new(), None)
        .unwrap();
    let waiting = reply["waitingId"].as_str().unwrap();
    assert!(matches!(sent.try_recv(), Ok(Command::Join { text, .. }) if text == "more"));
    agent.cancel(&generation, waiting).unwrap();
    agent.cancel(&generation, waiting).unwrap();
    assert!(matches!(sent.try_recv(), Ok(Command::Cancel { turn }) if turn == waiting));
    assert!(sent.try_recv().is_err());
    let s = state(&shared);
    assert!(s.waiting[0].cancelled);
    assert_eq!(s.phase, Phase::Running);
}

#[tokio::test]
async fn an_answer_is_only_taken_while_its_turn_runs() {
    let (agent, shared, generation, mut sent) = conversation(Phase::Running, 4);
    question(&mut state(&shared));
    assert_eq!(
        agent.permission(&generation, "turn", "other", None),
        Err(ManagerError::Stale)
    );
    state(&shared).phase = Phase::Cancelling;
    assert_eq!(
        agent.permission(&generation, "turn", "key", Some("yes".into())),
        Err(ManagerError::State)
    );
    state(&shared).phase = Phase::Running;
    agent
        .permission(&generation, "turn", "key", Some("yes".into()))
        .unwrap();
    assert!(matches!(
        sent.try_recv(),
        Ok(Command::Permission { option: Some(option), .. }) if option == "yes"
    ));
    // It stays open until the Agent has the answer.
    assert!(state(&shared).pending[0].claimed);
    // Stopped before it left, so it is not allowed any more.
    agent.cancel(&generation, "turn").unwrap();
    let choice =
        state(&shared).queued_permission_choice("turn", "key", &json!("question"), Some("yes"));
    assert_eq!(choice, Some(None));
}

#[tokio::test]
async fn a_proposal_is_decided_once() {
    let (agent, shared, generation, _sent) = conversation(Phase::Running, 4);
    let first = agent.propose_action(&generation, settings()).unwrap();
    let id = first["actionId"].as_str().unwrap();
    assert!(matches!(
        agent.decide_action(&generation, "other", id, true),
        Err(ManagerError::State)
    ));
    assert!(matches!(
        agent.decide_action(&generation, "turn", id, true),
        Ok(Decision::Apply(_))
    ));
    assert!(matches!(
        agent.decide_action(&generation, "turn", id, false),
        Err(ManagerError::Stale)
    ));
    let done = Outcome::Applied(json!({}));
    assert_eq!(
        agent.settle_action(&generation, id, done).unwrap()["status"],
        "applied"
    );
    let again = Outcome::Applied(json!({}));
    assert_eq!(
        agent.settle_action(&generation, id, again),
        Err(ManagerError::Stale)
    );
    assert_eq!(
        state(&shared).events.back().unwrap().value["kind"],
        "managementActionResult"
    );
}

#[tokio::test]
async fn a_proposal_of_a_finished_turn_can_still_be_declined() {
    let (agent, shared, generation, _sent) = conversation(Phase::Running, 4);
    let proposal = agent.propose_action(&generation, settings()).unwrap();
    let id = proposal["actionId"].as_str().unwrap();
    state(&shared).finish_turn();
    assert_eq!(
        agent.propose_action(&generation, settings()),
        Err(ManagerError::State)
    );
    assert!(matches!(
        agent.decide_action(&generation, "turn", id, false),
        Ok(Decision::Declined(_))
    ));
    let s = state(&shared);
    assert_eq!(s.events.back().unwrap().value["status"], "declined");
}

#[tokio::test]
async fn waiting_messages_take_their_turns_before_the_held_ones() {
    let (agent, shared, generation, _sent) = conversation(Phase::Running, 8);
    let join = |text: &str| agent.tell_meanwhile(&generation, text.into(), Vec::new(), None);
    let one = join("one").unwrap()["waitingId"].clone();
    join("two").unwrap();
    agent.prompt(&generation, "three".into()).unwrap();
    // Nothing may pass what the Host holds already.
    assert_eq!(join("four"), Err(ManagerError::State));
    let mut s = state(&shared);
    s.finish_turn();
    assert!(s.take_next_held().is_none());
    s.next_turn();
    assert_eq!((s.phase, json!(s.turn)), (Phase::Running, one));
    assert!(s.take_next_held().is_none());
    s.finish_turn();
    s.next_turn();
    s.finish_turn();
    s.next_turn();
    assert_eq!((s.phase, s.turn.as_deref()), (Phase::Ready, None));
    assert!(s.take_next_held().is_some());
    drop(s);
    assert_eq!(texts(&shared), ["one", "two", "three"]);
}

#[tokio::test]
async fn a_stopped_message_stops_the_turn_that_reads_it() {
    for joins in [true, false] {
        let (agent, shared, generation, _sent) = conversation(Phase::Running, 8);
        let reply = agent
            .tell_meanwhile(&generation, "more".into(), Vec::new(), None)
            .unwrap();
        let waiting = reply["waitingId"].as_str().unwrap();
        agent.cancel(&generation, waiting).unwrap();
        let mut s = state(&shared);
        if joins {
            s.joined(0);
            assert_eq!(s.turn.as_deref(), Some("turn"));
            assert_eq!(s.events.back().unwrap().value["joined"], true);
        } else {
            s.finish_turn();
            s.next_turn();
            assert_eq!(s.turn.as_deref(), Some(waiting));
        }
        assert_eq!((s.phase, s.stop_now), (Phase::Cancelling, true));
        assert!(s.waiting.is_empty());
    }
}

#[test]
fn the_end_of_a_turn_keeps_proposals_unless_it_was_stopped() {
    for (phase, after, status) in [
        (Phase::Running, Phase::Ready, "pendingApproval"),
        (Phase::Cancelling, Phase::Ready, "expired"),
        (Phase::Stopping, Phase::Stopping, "expired"),
    ] {
        let mut s = State::new(ManagementProvider::Claude);
        s.phase = phase;
        s.turn = Some("turn".into());
        s.stop_now = true;
        question(&mut s);
        s.actions.propose("turn", settings()).unwrap();
        s.finish_turn();
        assert_eq!(s.phase, after, "{phase:?}");
        assert_eq!(s.actions.all()[0]["status"], status, "{phase:?}");
        assert!(s.turn.is_none() && s.pending.is_empty() && !s.stop_now);
    }
}
