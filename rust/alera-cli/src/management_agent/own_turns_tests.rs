use super::super::*;
use super::RESUMED;
use crate::management_acp_transport::AcpWire;
use crate::management_native::{JOINED, OWN_TURN};
use tokio::io::{duplex, split, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

/// The translator of a vendor program, played by the test.
struct Program {
    read: BufReader<ReadHalf<DuplexStream>>,
    write: WriteHalf<DuplexStream>,
}

impl Program {
    async fn hears(&mut self) -> Value {
        let mut line = String::new();
        timeout(Duration::from_secs(5), self.read.read_line(&mut line))
            .await
            .expect("nothing was sent")
            .unwrap();
        serde_json::from_str(&line).unwrap()
    }

    async fn says(&mut self, message: Value) {
        let line = format!("{message}\n");
        self.write.write_all(line.as_bytes()).await.unwrap();
    }

    async fn answers(&mut self, asked: &Value, result: Value) {
        self.says(json!({"jsonrpc":"2.0","id":asked["id"],"result":result}))
            .await;
    }

    async fn updates(&mut self, update: Value) {
        self.says(json!({"jsonrpc":"2.0","method":"session/update",
            "params":{"sessionId":"s","update":update}}))
            .await;
    }

    async fn own(&mut self, state: &str) {
        self.updates(json!({"sessionUpdate":OWN_TURN,"state":state,"stopReason":"end_turn"}))
            .await;
    }

    async fn writes(&mut self, text: &str) {
        self.updates(json!({"sessionUpdate":"agent_message_chunk",
            "content":{"type":"text","text":text}}))
            .await;
    }
}

/// A quiet native chat of the group chat.
async fn quiet() -> (ManagementAgent, String, Program) {
    let (host, program) = duplex(65536);
    let (read, write) = split(program);
    let mut program = Program {
        read: BufReader::new(read),
        write,
    };
    let setup = tokio::spawn(async move {
        let asked = program.hears().await;
        program.answers(&asked, json!({"protocolVersion":1})).await;
        let asked = program.hears().await;
        program.answers(&asked, json!({"sessionId":"s"})).await;
        program
    });
    let (read, write) = split(host);
    let mut session = AcpSession::initialize(AcpWire::new(read, write), "test")
        .await
        .unwrap();
    session.test_as_native();
    let folder = std::env::current_dir().unwrap();
    session.open(&folder, &[], None).await.unwrap();
    let mut initial = State::new(ManagementProvider::Claude);
    initial.connection = Some(ManagementConnection::Native);
    initial.mcp_token = Some(zeroize::Zeroizing::new("a".repeat(64)));
    initial.renewed(crate::management_acp_transport::ToolsNow::New);
    initial.phase = Phase::Ready;
    let generation = initial.generation.clone();
    let shared = Arc::new(Mutex::new(initial));
    let driven = shared.clone();
    let (commands, receiver) = mpsc::channel(8);
    let task = tokio::spawn(async move {
        let _ = drive(&driven, &mut session, receiver, None).await;
    });
    let run = Run {
        shared,
        commands,
        task,
        persistence: None,
    };
    let agent = ManagementAgent {
        run: Some(run),
        ..Default::default()
    };
    (agent, generation, setup.await.unwrap())
}

async fn until(agent: &ManagementAgent, generation: &str, what: &str, times: usize) -> Vec<Value> {
    for _ in 0..500 {
        let events = agent.test_events(generation);
        if events.iter().filter(|event| event["kind"] == what).count() >= times {
            return events;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no {what}: {:?}", agent.test_events(generation));
}

/// What began or ended, with the message it is about.
fn course(events: &[Value]) -> Vec<(&str, &str)> {
    let events = events.iter().filter(|event| event["kind"] != "update");
    events
        .map(|event| {
            let about = event["message"].as_str().or(event["stopReason"].as_str());
            (event["kind"].as_str().unwrap(), about.unwrap_or("-"))
        })
        .collect()
}

#[tokio::test]
async fn a_turn_nobody_asked_for_may_act_like_any_other() {
    let (agent, generation, mut program) = quiet().await;
    assert!(agent.mcp_session_owner(&generation).is_err());
    program.own("began").await;
    let events = until(&agent, &generation, "userPrompt", 1).await;
    assert_eq!(
        (&events[0]["origin"], &events[0]["background"]),
        (&json!("wake"), &json!(true))
    );
    assert!(events[0]["private"].is_null());
    // The same rule decides whether a tool may propose an action.
    assert!(agent.mcp_session_owner(&generation).is_ok());

    let title = "mcp__alera-management__alera_list_projects";
    let call = json!({"toolCallId":"t","title":title,"rawInput":{"limit":1}});
    let mut told = call.clone();
    told["sessionUpdate"] = json!("tool_call");
    program.updates(told).await;
    program
        .says(
            json!({"jsonrpc":"2.0","id":"q","method":"session/request_permission",
            "params":{"sessionId":"s","toolCall":call,"options":[
                {"optionId":"allow","name":"Allow Once","kind":"allow_once"}]}}),
        )
        .await;
    let answer = program.hears().await;
    assert_eq!(answer["result"]["outcome"]["optionId"], "allow");

    program.writes("Red.").await;
    program.own("ended").await;
    let events = until(&agent, &generation, "promptFinished", 1).await;
    assert_eq!(events.last().unwrap()["stopReason"], "end_turn");
    assert_eq!(events.last().unwrap()["turnId"], events[0]["turnId"]);
    assert!(agent.mcp_session_owner(&generation).is_err());
}

#[tokio::test]
async fn a_message_that_crossed_such_a_turn_is_answered_once_after_it() {
    let (agent, generation, mut program) = quiet().await;
    let send = |text: &str, id: &str| {
        agent.tell_from_room(&generation, text.into(), Vec::new(), false, id)
    };
    send("Well?", "a").unwrap();
    let first = program.hears().await;
    until(&agent, &generation, "userPrompt", 1).await;
    program.own("began").await;
    until(&agent, &generation, "userPrompt", 2).await;
    // Another one is read within the turn that runs.
    send("And this?", "b").unwrap();
    let second = program.hears().await;
    program.writes("Red.").await;
    program.own("ended").await;
    until(&agent, &generation, RESUMED, 1).await;
    program.writes("Yes.").await;
    program.answers(&second, json!({"stopReason":JOINED})).await;
    program
        .answers(&first, json!({"stopReason":"end_turn"}))
        .await;
    let events = until(&agent, &generation, "promptFinished", 2).await;
    assert_eq!(
        course(&events),
        [
            ("userPrompt", "a"),
            ("userPrompt", "-"),
            ("promptFinished", "end_turn"),
            (RESUMED, "a"),
            ("userPrompt", "b"),
            ("promptFinished", "end_turn"),
        ]
    );
    // It keeps its turn, which others may follow.
    let resumed = events
        .iter()
        .find(|event| event["kind"] == RESUMED)
        .unwrap();
    assert_eq!(resumed["turnId"], events[0]["turnId"]);
}

#[tokio::test]
async fn a_turn_that_is_only_known_at_its_end_is_told_apart() {
    let (agent, generation, mut program) = quiet().await;
    agent
        .tell_from_room(&generation, "Well?".into(), Vec::new(), false, "a")
        .unwrap();
    let asked = program.hears().await;
    program.writes("Red.").await;
    program.own("ended").await;
    program.writes("Yes.").await;
    program
        .answers(&asked, json!({"stopReason":"end_turn"}))
        .await;
    let events = until(&agent, &generation, "promptFinished", 1).await;
    let wanted = [
        ("userPrompt", "a"),
        (RESUMED, "a"),
        ("promptFinished", "end_turn"),
    ];
    assert_eq!(course(&events), wanted);
}

#[test]
fn a_waiting_message_survives_the_host_and_a_private_talk_stays_private() {
    let mut s = State::new(ManagementProvider::Claude);
    s.phase = Phase::Running;
    s.turn = Some("asked".into());
    s.push(json!({"kind":"userPrompt","turnId":"before","text":"Look"}));
    s.heard_about_own_turns(&json!({"state":"left","task":"t"}));
    s.push(
        json!({"kind":"userPrompt","turnId":"asked","text":"Well?","origin":"room","message":"a"}),
    );
    s.answers = Some("a".into());
    s.heard_about_own_turns(&json!({"state":"back","task":"t"}));
    s.begin_own_turn();
    // The subagent was started before the message that waits now.
    assert_eq!(s.reads.as_ref().unwrap()["private"], true);
    assert!(s.is_postponed("asked") && s.answers.is_none());
    assert!(s.unread().is_empty());
    let saved = serde_json::to_vec(&s.waiting).unwrap();
    s.waiting = serde_json::from_slice(&saved).unwrap();
    s.finish_turn();
    s.next_turn();
    assert_eq!(
        (s.turn.as_deref(), s.answers.as_deref()),
        (Some("asked"), Some("a"))
    );
    assert_eq!(s.began.as_ref().unwrap()["kind"], RESUMED);
    assert!(!s.is_postponed("asked"));
}

#[tokio::test]
async fn a_stopped_message_is_not_carried_out_after_such_a_turn() {
    // The stop meets the message before the turn of its own begins, and after.
    for before in [true, false] {
        let (agent, generation, mut program) = quiet().await;
        agent
            .tell_from_room(&generation, "Delete it".into(), Vec::new(), false, "a")
            .unwrap();
        let asked = program.hears().await;
        let events = until(&agent, &generation, "userPrompt", 1).await;
        let turn = events[0]["turnId"].as_str().unwrap();
        if before {
            agent.cancel(&generation, turn).unwrap();
            let stop = program.hears().await;
            assert_eq!(stop["params"]["requestId"], asked["id"]);
        }
        program.own("began").await;
        until(&agent, &generation, "userPrompt", 2).await;
        if !before {
            agent.cancel(&generation, turn).unwrap();
            let stop = program.hears().await;
            assert_eq!(stop["method"], crate::management_native::WITHDRAW);
            assert_eq!(stop["params"]["requestId"], asked["id"]);
        }
        // What runs meanwhile goes on.
        assert_eq!(agent.status()["phase"], "running");
        program.writes("Red.").await;
        program.own("ended").await;
        until(&agent, &generation, RESUMED, 1).await;
        assert_eq!(agent.status()["phase"], "cancelling");
        let stop = program.hears().await;
        assert_eq!(stop["method"], "session/cancel");
        program
            .answers(&asked, json!({"stopReason":"cancelled"}))
            .await;
        let events = until(&agent, &generation, "promptFinished", 2).await;
        assert_eq!(
            course(&events)[2..],
            [
                ("promptFinished", "end_turn"),
                (RESUMED, "a"),
                ("promptFinished", "cancelled"),
            ]
        );
    }
}

#[test]
fn a_message_after_a_late_split_can_be_followed_and_stopped() {
    let mut s = State::new(ManagementProvider::Claude);
    s.connection = Some(ManagementConnection::Native);
    s.push(json!({"kind":"userPrompt","turnId":"own","text":"Between us"}));
    s.heard_about_own_turns(&json!({"state":"left","task":"t"}));
    s.phase = Phase::Running;
    s.turn = Some("asked".into());
    s.push(
        json!({"kind":"userPrompt","turnId":"asked","text":"Well?","origin":"room","message":"a"}),
    );
    assert!(s.is_unsure());
    s.heard_about_own_turns(&json!({"state":"back","task":"t"}));
    s.was_own_turn();
    let began = s.began.clone().unwrap();
    assert_eq!(began["beforePrivate"], true);
    assert!(began["private"].is_null() && super::is_for_room(&began));
    // From here on the program says when it reads a message.
    s.heard_about_own_turns(&json!({"state":"echoes"}));
    assert!(!s.is_unsure());
    assert_eq!(s.events.back().unwrap().value["kind"], super::CERTAIN);
    s.finish_turn();
    s.push(json!({"kind":"userPrompt","turnId":"next","text":"And?","origin":"room"}));
    assert!(s.began.unwrap()["unsure"].is_null());
}
