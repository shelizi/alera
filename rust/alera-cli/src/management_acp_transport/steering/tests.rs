use super::*;
use tokio::io::{duplex, split, AsyncBufReadExt, AsyncWriteExt, DuplexStream, ReadHalf, WriteHalf};

type Client = AcpSession<ReadHalf<DuplexStream>, WriteHalf<DuplexStream>>;

struct Agent {
    read: BufReader<ReadHalf<DuplexStream>>,
    write: WriteHalf<DuplexStream>,
}

impl Agent {
    async fn hears(&mut self) -> Value {
        let mut line = String::new();
        timeout(Duration::from_secs(5), self.read.read_line(&mut line))
            .await
            .expect("nothing was sent")
            .unwrap();
        serde_json::from_str(&line).unwrap()
    }

    /// The text and the method of the next message.
    async fn gets(&mut self, method: &str) -> (Value, String) {
        let request = self.hears().await;
        assert_eq!(request["method"], method);
        let text = request["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap_or_default();
        (request["id"].clone(), text.to_owned())
    }

    async fn silent(&mut self) {
        let mut line = String::new();
        let heard = timeout(Duration::from_millis(50), self.read.read_line(&mut line)).await;
        assert!(heard.is_err(), "{line}");
    }

    async fn says(&mut self, message: Value) {
        self.write
            .write_all(format!("{message}\n").as_bytes())
            .await
            .unwrap();
    }

    async fn answers(&mut self, id: &Value, result: Value) {
        self.says(json!({"jsonrpc":"2.0","id":id,"result":result}))
            .await;
    }

    async fn refuses(&mut self, id: &Value, code: i64) {
        self.says(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":"no"}}))
            .await;
    }

    async fn asks(&mut self) {
        self.says(
            json!({"jsonrpc":"2.0","id":"ask","method":"session/request_permission",
            "params":{"sessionId":"s","toolCall":{"toolCallId":"t","title":"T"},
                "options":[{"optionId":"yes","name":"Yes","kind":"allow_once"}]}}),
        )
        .await;
    }
}

/// A session that takes messages this way, with one turn running.
async fn working(way: Steering) -> (Client, Agent, Value) {
    let (client, agent) = duplex(65536);
    let (read, write) = split(client);
    let (agent_read, agent_write) = split(agent);
    let mut agent = Agent {
        read: BufReader::new(agent_read),
        write: agent_write,
    };
    let setup = tokio::spawn(async move {
        let init = agent.hears().await;
        agent
            .answers(&init["id"], json!({"protocolVersion":1}))
            .await;
        let new = agent.hears().await;
        agent.answers(&new["id"], json!({"sessionId":"s"})).await;
        agent
    });
    let mut client = AcpSession::initialize(AcpWire::new(read, write), "test")
        .await
        .unwrap();
    client
        .open(&std::env::current_dir().unwrap(), &[], None)
        .await
        .unwrap();
    client.steers.way = way;
    let mut agent = setup.await.unwrap();
    client.start_prompt_with("first", Vec::new()).await.unwrap();
    let (first, _) = agent.gets("session/prompt").await;
    (client, agent, first)
}

async fn next(client: &mut Client) -> AcpEvent {
    timeout(Duration::from_secs(5), client.next_event())
        .await
        .expect("no event")
        .unwrap()
}

async fn quiet(client: &mut Client) {
    assert!(timeout(Duration::from_millis(50), client.next_event())
        .await
        .is_err());
}

async fn finishes(client: &mut Client, wanted: &str) {
    match next(client).await {
        AcpEvent::PromptFinished { stop_reason } => assert_eq!(stop_reason, wanted),
        _ => panic!("the turn goes on"),
    }
}

async fn joins(client: &mut Client, wanted: usize) {
    assert!(matches!(next(client).await, AcpEvent::Joined(at) if at == wanted));
}

fn done() -> Value {
    json!({"stopReason":"end_turn"})
}

#[test]
fn only_an_agent_that_says_so_takes_messages() {
    use ManagementProvider as P;
    let of = |provider, agent: (&str, &str), rest: Value| {
        let mut init = json!({"protocolVersion":1,"agentInfo":{"name":agent.0,"version":agent.1}});
        init.as_object_mut()
            .unwrap()
            .extend(rest.as_object().unwrap().clone());
        Steering::of(provider, &init)
    };
    let steers = json!({"_meta":{"steering":{"supported":true}}});
    let codex = "@agentclientprotocol/codex-acp";
    let claude = "@agentclientprotocol/claude-agent-acp";
    assert_eq!(
        of(P::Codex, (codex, "2.18.0"), steers.clone()),
        Steering::Request
    );
    assert_eq!(
        of(P::Codex, (codex, "2.3.0"), steers.clone()),
        Steering::Unsupported
    );
    assert_eq!(
        of(P::Codex, (codex, "2.18.0"), json!({})),
        Steering::Unsupported
    );
    assert_eq!(
        of(P::Claude, (claude, "0.119.2"), steers.clone()),
        Steering::Request
    );
    assert_eq!(
        of(P::Claude, (claude, "0.89.0"), steers.clone()),
        Steering::Unsupported
    );
    assert_eq!(
        of(P::Pi, ("openma-pi-acp", "0.1.9"), steers),
        Steering::Request
    );
    let midway = json!({"agentCapabilities":{"_meta":{"cognition.ai/midTurnPrompts":true}}});
    assert_eq!(
        of(P::Devin, ("Devin", "3000.18.13"), midway.clone()),
        Steering::Prompt
    );
    assert_eq!(
        of(P::Devin, ("Devin", "3000.1.1"), json!({})),
        Steering::Unsupported
    );
    assert_eq!(
        of(
            P::Antigravity,
            ("Antigravity ACP Server", "1.6.4"),
            json!({})
        ),
        Steering::Prompt
    );
    assert_eq!(
        of(
            P::Antigravity,
            ("Antigravity ACP Server", "1.5.30"),
            json!({})
        ),
        Steering::Unsupported
    );
    assert_eq!(
        of(P::Antigravity, ("other", "1"), json!({})),
        Steering::Unsupported
    );
    for provider in [P::Grok, P::Vibe] {
        assert_eq!(
            of(provider, ("x", "2.0.25"), midway.clone()),
            Steering::Unsupported
        );
    }
}

#[tokio::test]
async fn an_agent_without_support_gets_nothing_while_it_works() {
    let (mut client, mut agent, _) = working(Steering::Unsupported).await;
    assert!(matches!(
        client.join_prompt("more", vec![]).await,
        Err(AcpError::InvalidState)
    ));
    agent.silent().await;
}

#[tokio::test]
async fn a_steered_message_joins_the_turn_and_a_refused_one_is_the_next() {
    let (mut client, mut agent, first) = working(Steering::Request).await;
    client.join_prompt("read", vec![]).await.unwrap();
    client.join_prompt("late", vec![]).await.unwrap();
    let request = agent.hears().await;
    assert_eq!(request["method"], "_session/steering");
    assert_eq!(
        request["params"]["_meta"]["steering"]["idleBehavior"],
        "promptRequired"
    );
    let (late, _) = agent.gets("_session/steering").await;
    agent
        .answers(&request["id"], json!({"outcome":"injected"}))
        .await;
    joins(&mut client, 0).await;
    agent
        .answers(&late, json!({"outcome":"promptRequired"}))
        .await;
    quiet(&mut client).await;
    agent.silent().await;
    agent.answers(&first, done()).await;
    finishes(&mut client, "end_turn").await;
    // Exactly once.
    let (second, text) = agent.gets("session/prompt").await;
    assert_eq!(text, "late");
    agent.silent().await;
    agent.answers(&second, done()).await;
    finishes(&mut client, "end_turn").await;
}

#[tokio::test]
async fn an_unanswered_steer_waits_for_its_answer_after_the_turn() {
    for (outcome, sent_again) in [("injected", false), ("promptRequired", true)] {
        let (mut client, mut agent, first) = working(Steering::Request).await;
        client.join_prompt("more", vec![]).await.unwrap();
        let (steer, _) = agent.gets("_session/steering").await;
        agent.answers(&first, done()).await;
        finishes(&mut client, "end_turn").await;
        assert_eq!(client.open_prompts(), (true, 0));
        agent.silent().await;
        agent.answers(&steer, json!({"outcome":outcome})).await;
        if sent_again {
            quiet(&mut client).await;
            let (second, text) = agent.gets("session/prompt").await;
            assert_eq!(text, "more");
            agent.answers(&second, done()).await;
        }
        finishes(&mut client, "end_turn").await;
        agent.silent().await;
        assert_eq!(client.open_prompts(), (false, 0));
    }
}

#[tokio::test]
async fn a_stop_before_the_answer_does_not_send_the_message_again() {
    let (mut client, mut agent, first) = working(Steering::Request).await;
    client.join_prompt("more", vec![]).await.unwrap();
    let (steer, _) = agent.gets("_session/steering").await;
    agent.answers(&first, done()).await;
    finishes(&mut client, "end_turn").await;
    client.cancel().await.unwrap();
    assert_eq!(agent.hears().await["method"], "session/cancel");
    agent
        .answers(&steer, json!({"outcome":"promptRequired"}))
        .await;
    finishes(&mut client, "cancelled").await;
    agent.silent().await;
}

#[tokio::test]
async fn another_prompt_joins_whichever_answer_comes_first() {
    // Antigravity answers the older one early, Devin all of them at the end.
    let (mut client, mut agent, first) = working(Steering::Prompt).await;
    client.join_prompt("more", vec![]).await.unwrap();
    let (second, text) = agent.gets("session/prompt").await;
    assert_eq!(text, "more");
    agent.answers(&first, done()).await;
    joins(&mut client, 0).await;
    assert_eq!(client.open_prompts(), (true, 0));
    client.join_prompt("third", vec![]).await.unwrap();
    let (third, _) = agent.gets("session/prompt").await;
    agent.answers(&third, done()).await;
    joins(&mut client, 0).await;
    agent.answers(&second, done()).await;
    finishes(&mut client, "end_turn").await;
    agent.silent().await;
}

#[tokio::test]
async fn an_open_question_holds_another_prompt_back_but_not_a_steer() {
    for way in [Steering::Prompt, Steering::Request] {
        let (mut client, mut agent, first) = working(way).await;
        agent.asks().await;
        let AcpEvent::Permission { id, .. } = next(&mut client).await else {
            panic!("no question");
        };
        client.join_prompt("more", vec![]).await.unwrap();
        if way == Steering::Request {
            agent.gets("_session/steering").await;
            continue;
        }
        agent.silent().await;
        client.answer_permission(&id, Some("yes")).await.unwrap();
        assert_eq!(agent.hears().await["id"], "ask");
        agent.answers(&first, done()).await;
        finishes(&mut client, "end_turn").await;
        assert_eq!(agent.gets("session/prompt").await.1, "more");
    }
}

#[tokio::test]
async fn a_failed_prompt_is_sent_again_only_when_it_never_ran() {
    for (code, sent_again) in [(-32600, true), (-32603, false)] {
        let (mut client, mut agent, first) = working(Steering::Prompt).await;
        client.join_prompt("more", vec![]).await.unwrap();
        let (second, _) = agent.gets("session/prompt").await;
        agent.refuses(&second, code).await;
        quiet(&mut client).await;
        agent.answers(&first, done()).await;
        finishes(&mut client, "end_turn").await;
        if sent_again {
            assert_eq!(agent.gets("session/prompt").await.1, "more");
        } else {
            assert!(matches!(
                next(&mut client).await,
                AcpEvent::PromptRejected { code: -32603, .. }
            ));
            agent.silent().await;
            assert_eq!(client.open_prompts(), (false, 0));
        }
    }
}

#[tokio::test]
async fn a_stop_ends_every_prompt_in_order() {
    let (mut client, mut agent, first) = working(Steering::Prompt).await;
    client.join_prompt("more", vec![]).await.unwrap();
    let (second, _) = agent.gets("session/prompt").await;
    client.cancel().await.unwrap();
    assert_eq!(agent.hears().await["method"], "session/cancel");
    for id in [first, second] {
        agent.answers(&id, json!({"stopReason":"cancelled"})).await;
        finishes(&mut client, "cancelled").await;
    }
    agent.silent().await;
}

#[tokio::test]
async fn the_next_host_still_knows_what_waits() {
    let (mut client, mut agent, _) = working(Steering::Request).await;
    client.join_prompt("more", vec![]).await.unwrap();
    agent.gets("_session/steering").await;
    let kept: Steers = serde_json::from_value(json!(client.steers)).unwrap();
    assert_eq!((kept.way, kept.len()), (Steering::Request, 1));
    // An older Host kept nothing about it.
    let old: Steers =
        serde_json::from_value(json!({"way":"Unsupported","waiting":[],"unsettled":null})).unwrap();
    assert_eq!(old.len(), 0);
}
