use super::*;
use crate::management_acp_transport::AcpWire;
use tokio::io::{duplex, split, AsyncBufReadExt, AsyncWriteExt, BufReader};

/// A native Claude Code from an earlier version, between two turns.
fn older() -> State {
    let mut s = State::new(ManagementProvider::Claude);
    s.connection = Some(ManagementConnection::Native);
    s.mcp_token = Some(zeroize::Zeroizing::new("a".repeat(64)));
    s.native_session_id = Some("s".into());
    s.native_bound = true;
    s.load_session = true;
    s.phase = Phase::Ready;
    s
}

#[test]
fn only_a_bot_with_other_tools_needs_new_ones() {
    let mut s = older();
    assert!(s.has_older_tools() && s.exchanges_tools());
    s.renewed(ToolsNow::New);
    assert!(!s.has_older_tools() && s.tools.note.is_none());
    s.tools.has = Some("other".into());
    assert!(s.has_older_tools());
    s.mcp_token = None;
    assert!(!s.has_older_tools(), "it has no tools of Alera at all");
    s.connection = Some(ManagementConnection::Acp);
    assert!(!s.exchanges_tools());
}

#[tokio::test]
async fn newer_tools_are_offered_once_and_a_bot_without_any_is_closed_when_idle() {
    let root = tempfile::tempdir().unwrap();
    let persistence = SessionPersistence {
        store: RuntimeStore::open_for_test(root.path()).await.unwrap(),
        id: "chat".into(),
        gate: Default::default(),
        choices: None,
        folder: root.path().join("bots").join("bot"),
    };
    let (host, program) = duplex(65536);
    let (from_host, mut to_host) = split(program);
    let mut from_host = BufReader::new(from_host).lines();
    let program = tokio::spawn(async move {
        let mut methods = Vec::new();
        while let Some(line) = from_host.next_line().await.unwrap() {
            let asked: Value = serde_json::from_str(&line).unwrap();
            let result = match asked["method"].as_str().unwrap() {
                "initialize" => {
                    json!({"protocolVersion":1,"agentCapabilities":{"loadSession":true}})
                }
                "session/new" => json!({"sessionId":"s"}),
                _ => {
                    let servers = &asked["params"]["mcpServers"];
                    assert_eq!(servers[0]["env"][3]["value"], current());
                    json!({"tools":null})
                }
            };
            methods.push(asked["method"].as_str().unwrap().to_owned());
            let answer = json!({"jsonrpc":"2.0","id":asked["id"],"result":result});
            let answer = format!("{answer}\n");
            to_host.write_all(answer.as_bytes()).await.unwrap();
        }
        methods
    });
    let (read, write) = split(host);
    let mut session = AcpSession::initialize(AcpWire::new(read, write), "test")
        .await
        .unwrap();
    session.test_as_native();
    session.open(root.path(), &[], None).await.unwrap();

    let shared: Shared = Arc::new(Mutex::new(older()));
    let kept = Some(&persistence);
    state(&shared).phase = Phase::Running;
    assert!(!offer(&shared, &mut session, kept).await.unwrap());
    assert!(!state(&shared).tools.asked, "not during a turn");
    state(&shared).phase = Phase::Ready;
    for _ in 0..2 {
        assert!(!offer(&shared, &mut session, kept).await.unwrap());
    }
    let message = session.receive_message().await.unwrap();
    let event = session.handle_message(message).await.unwrap();
    let Some(AcpEvent::ToolsRenewed(now)) = event else {
        panic!("no answer about the tools");
    };
    assert_eq!(now, ToolsNow::Missing);
    // A message that already waits is answered first.
    state(&shared).turn = Some("turn".into());
    let closes = answered(&shared, &mut session, kept, now).await.unwrap();
    assert!(!closes);
    assert_eq!(state(&shared).tools.note, Some(LOST));
    state(&shared).turn = None;
    assert!(offer(&shared, &mut session, kept).await.unwrap());
    assert_eq!(state(&shared).phase, Phase::Stopping);
    drop(session);
    let methods = program.await.unwrap();
    assert_eq!(methods, ["initialize", "session/new", RENEW]);
}

const RENEW: &str = crate::management_native::RENEW_TOOLS;
