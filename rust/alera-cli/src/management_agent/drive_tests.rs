//! The course of a conversation as the Agent sees it. The test plays the Agent,
//! so the order of what meets is fixed.
use super::*;
use crate::management_acp_transport::AcpWire;
use crate::management_native::{JOINED, WITHDRAW};
use tokio::io::{duplex, split, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::oneshot;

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

    async fn asks(&mut self, input: Value) {
        let call = json!({"toolCallId":"call","title":"Run it","kind":"execute",
            "rawInput":input});
        let mut told = call.clone();
        told["sessionUpdate"] = json!("tool_call");
        self.says(json!({"jsonrpc":"2.0","method":"session/update",
            "params":{"sessionId":"s","update":told}}))
            .await;
        self.says(
            json!({"jsonrpc":"2.0","id":"question","method":"session/request_permission",
            "params":{"sessionId":"s","toolCall":call,"options":[
                {"optionId":"yes","name":"Allow","kind":"allow_once"}]}}),
        )
        .await;
    }
}

struct Chat {
    agent: ManagementAgent,
    generation: String,
    program: Program,
    /// How `drive` returned.
    ended: oneshot::Receiver<Result<(), AcpError>>,
}

impl Chat {
    /// `native` takes messages while it works. `stopping` is a turn that the
    /// last Host was asked to stop and did not tell the Agent about.
    async fn new(native: bool, stopping: bool) -> Self {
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
        if native {
            session.test_as_native();
        }
        let folder = std::env::current_dir().unwrap();
        session.open(&folder, &[], None).await.unwrap();
        let mut initial = State::new(ManagementProvider::Claude);
        initial.connection = native.then_some(ManagementConnection::Native);
        initial.mcp_token = Some(zeroize::Zeroizing::new("a".repeat(64)));
        initial.phase = Phase::Ready;
        if stopping {
            session.start_prompt_with("go", Vec::new()).await.unwrap();
            initial.phase = Phase::Cancelling;
            initial.turn = Some("turn".into());
        }
        let generation = initial.generation.clone();
        let shared = Arc::new(Mutex::new(initial));
        let driven = shared.clone();
        let (commands, receiver) = mpsc::channel(8);
        let (done, ended) = oneshot::channel();
        let task = tokio::spawn(async move {
            let _ = done.send(drive(&driven, &mut session, receiver, None).await);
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
        Self {
            agent,
            generation,
            program: setup.await.unwrap(),
            ended,
        }
    }

    fn prompt(&self, text: &str) -> Value {
        self.agent.prompt(&self.generation, text.into()).unwrap()["turnId"].clone()
    }

    fn join(&self, text: &str) -> Value {
        let reply = self
            .agent
            .tell_meanwhile(&self.generation, text.into(), Vec::new(), None);
        reply.unwrap()["waitingId"].clone()
    }

    fn stop(&self, turn: &Value) {
        let turn = turn.as_str().unwrap();
        self.agent.cancel(&self.generation, turn).unwrap();
    }

    async fn until(&self, what: &str, times: usize) -> Vec<Value> {
        for _ in 0..500 {
            let events = self.agent.test_events(&self.generation);
            if events.iter().filter(|e| e["kind"] == what).count() >= times {
                return events;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no {what}: {:?}", self.agent.test_events(&self.generation));
    }
}

fn of_kind<'a>(events: &'a [Value], kind: &str) -> Vec<&'a Value> {
    events.iter().filter(|e| e["kind"] == kind).collect()
}

#[tokio::test]
async fn an_answer_that_a_stop_overtakes_refuses() {
    let mut chat = Chat::new(true, false).await;
    let turn = chat.prompt("go");
    let asked = chat.program.hears().await;
    chat.program.asks(json!({})).await;
    chat.until("permission", 1).await;
    let status = chat.agent.status();
    let key = status["permissions"][0]["key"].as_str().unwrap();
    // Nothing runs between the two, so the answer did not leave yet.
    chat.agent
        .permission(
            &chat.generation,
            turn.as_str().unwrap(),
            key,
            Some("yes".into()),
        )
        .unwrap();
    chat.stop(&turn);
    let reply = chat.program.hears().await;
    assert_eq!(reply["id"], "question");
    assert_eq!(reply["result"]["outcome"]["outcome"], "cancelled");
    let stop = chat.program.hears().await;
    assert_eq!(stop["method"], "session/cancel");
    assert_eq!(stop["params"]["requestId"], asked["id"]);
    chat.program
        .answers(&asked, json!({"stopReason":"cancelled"}))
        .await;
    let events = chat.until("promptFinished", 1).await;
    assert!(of_kind(&events, "permissionAnswered").is_empty());
    assert_eq!(
        of_kind(&events, "permissionCancelled")[0]["reason"],
        "reviewChangedOrCancelled"
    );
    assert_eq!(chat.agent.status()["phase"], "ready");
}

#[tokio::test]
async fn a_stop_refuses_the_open_question_and_the_next_message_follows() {
    let mut chat = Chat::new(true, false).await;
    let turn = chat.prompt("go");
    let asked = chat.program.hears().await;
    chat.program.asks(json!({})).await;
    chat.until("permission", 1).await;
    let next = chat.prompt("next");
    chat.stop(&turn);
    let stop = chat.program.hears().await;
    assert_eq!(stop["method"], "session/cancel");
    let reply = chat.program.hears().await;
    assert_eq!(reply["result"]["outcome"]["outcome"], "cancelled");
    chat.program
        .answers(&asked, json!({"stopReason":"cancelled"}))
        .await;
    let second = chat.program.hears().await;
    assert_eq!(second["params"]["prompt"][0]["text"], "next");
    let events = chat.until("userPrompt", 2).await;
    assert_eq!(of_kind(&events, "userPrompt")[1]["turnId"], next);
    assert_eq!(chat.agent.status()["permissions"], json!([]));
}

#[tokio::test]
async fn a_question_that_cannot_be_shown_is_refused() {
    let mut chat = Chat::new(true, false).await;
    chat.prompt("go");
    chat.program.hears().await;
    chat.program
        .asks(json!({"text":"x".repeat(MAX_PERMISSION_BYTES)}))
        .await;
    let reply = chat.program.hears().await;
    assert_eq!(reply["result"]["outcome"]["outcome"], "cancelled");
    let events = chat.until("permissionCancelled", 1).await;
    assert_eq!(
        of_kind(&events, "permissionCancelled")[0]["reason"],
        "oversizedRequest"
    );
    assert_eq!(chat.agent.status()["permissions"], json!([]));
}

#[tokio::test]
async fn a_refused_message_ends_its_turn_and_the_next_one_follows() {
    let mut chat = Chat::new(false, false).await;
    chat.prompt("one");
    chat.prompt("two");
    let asked = chat.program.hears().await;
    chat.program
        .says(json!({"jsonrpc":"2.0","id":asked["id"],
            "error":{"code":-32000,"message":"no"}}))
        .await;
    let next = chat.program.hears().await;
    assert_eq!(next["params"]["prompt"][0]["text"], "two");
    let events = chat.until("userPrompt", 2).await;
    assert_eq!(of_kind(&events, "promptRejected")[0]["code"], -32000);
}

#[tokio::test]
async fn a_withdrawn_message_that_was_read_anyway_stops_the_turn() {
    let mut chat = Chat::new(true, false).await;
    let turn = chat.prompt("go");
    let asked = chat.program.hears().await;
    let waiting = chat.join("also");
    let second = chat.program.hears().await;
    assert_eq!(second["method"], "session/prompt");
    chat.stop(&waiting);
    let withdrawn = chat.program.hears().await;
    assert_eq!(withdrawn["method"], WITHDRAW);
    assert_eq!(withdrawn["params"]["requestId"], second["id"]);
    chat.program
        .answers(&second, json!({"stopReason":JOINED}))
        .await;
    let stop = chat.program.hears().await;
    assert_eq!(stop["method"], "session/cancel");
    assert_eq!(stop["params"]["requestId"], asked["id"]);
    let events = chat.until("userPrompt", 2).await;
    let joined = of_kind(&events, "userPrompt")[1];
    assert_eq!(
        (&joined["joined"], &joined["turnId"]),
        (&json!(true), &turn)
    );
    chat.program
        .answers(&asked, json!({"stopReason":"cancelled"}))
        .await;
    chat.until("promptFinished", 1).await;
    assert_eq!(chat.agent.status()["phase"], "ready");
}

#[tokio::test]
async fn a_message_the_turn_did_not_read_gets_a_turn_of_its_own() {
    let mut chat = Chat::new(true, false).await;
    chat.prompt("go");
    let asked = chat.program.hears().await;
    let waiting = chat.join("also");
    let second = chat.program.hears().await;
    chat.program
        .answers(&asked, json!({"stopReason":"end_turn"}))
        .await;
    let events = chat.until("userPrompt", 2).await;
    let next = of_kind(&events, "userPrompt")[1];
    assert_eq!(next["turnId"], waiting);
    assert!(next["joined"].is_null());
    assert_eq!(chat.agent.status()["phase"], "running");
    chat.program
        .answers(&second, json!({"stopReason":"end_turn"}))
        .await;
    chat.until("promptFinished", 2).await;
    assert_eq!(chat.agent.status()["phase"], "ready");
}

#[tokio::test]
async fn a_stop_the_last_host_did_not_send_is_sent_by_the_next() {
    let mut chat = Chat::new(true, true).await;
    let asked = chat.program.hears().await;
    assert_eq!(asked["method"], "session/prompt");
    let stop = chat.program.hears().await;
    assert_eq!(stop["method"], "session/cancel");
    chat.program
        .answers(&asked, json!({"stopReason":"cancelled"}))
        .await;
    chat.until("promptFinished", 1).await;
    assert_eq!(chat.agent.status()["phase"], "ready");
}

#[tokio::test]
async fn a_stop_the_agent_never_answers_ends_the_conversation() {
    let mut chat = Chat::new(true, false).await;
    let turn = chat.prompt("go");
    chat.program.hears().await;
    chat.stop(&turn);
    let stop = chat.program.hears().await;
    assert_eq!(stop["method"], "session/cancel");
    // From here on only the deadline can happen.
    tokio::time::pause();
    assert!(matches!(chat.ended.await, Ok(Err(AcpError::Timeout))));
}
