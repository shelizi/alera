use super::*;
use crate::management_acp_transport::AcpWire;
use tokio::io::{
    duplex, split, AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf,
};

type Session = AcpSession<ReadHalf<DuplexStream>, WriteHalf<DuplexStream>>;

struct Devin {
    reader: BufReader<ReadHalf<DuplexStream>>,
    writer: WriteHalf<DuplexStream>,
}

impl Devin {
    async fn read(&mut self) -> Value {
        let mut line = String::new();
        assert!(self.reader.read_line(&mut line).await.unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }

    async fn write(&mut self, message: Value) {
        let line = format!("{message}\n");
        self.writer.write_all(line.as_bytes()).await.unwrap();
    }

    async fn answer(&mut self, request: &Value, result: Value) {
        self.write(json!({"jsonrpc":"2.0","id":request["id"],"result":result}))
            .await;
    }

    async fn update(&mut self, update: Value) {
        self.write(json!({"jsonrpc":"2.0","method":"session/update",
            "params":{"sessionId":"devin","update":update}}))
            .await;
    }
}

fn mode(current: &str, offered: &[&str]) -> Value {
    let options: Vec<_> = offered
        .iter()
        .map(|value| json!({"value":value,"name":value}))
        .collect();
    json!([{"id":"mode","name":"Session Mode","category":"mode","type":"select",
        "currentValue":current,"options":options}])
}

/// A session that was opened in Devin's usual mode, and its other end.
async fn opened(offered: &'static [&'static str]) -> (Session, Devin) {
    let (client, adapter) = duplex(65536);
    let (read, write) = split(client);
    let (adapter_read, writer) = split(adapter);
    let mut devin = Devin {
        reader: BufReader::new(adapter_read),
        writer,
    };
    let answering = tokio::spawn(async move {
        let init = devin.read().await;
        devin.answer(&init, json!({"protocolVersion":1})).await;
        let new = devin.read().await;
        let result = json!({"sessionId":"devin","configOptions":mode("accept-edits", offered)});
        devin.answer(&new, result).await;
        devin
    });
    let mut session = AcpSession::initialize(AcpWire::new(read, write), "test")
        .await
        .unwrap();
    session.set_provider(ManagementProvider::Devin);
    session
        .open(&std::env::current_dir().unwrap(), &[], None)
        .await
        .unwrap();
    (session, answering.await.unwrap())
}

#[tokio::test]
async fn nothing_is_sent_when_ask_mode_is_not_confirmed() {
    let (mut session, mut devin) = opened(&["accept-edits", "ask"]).await;
    let refusing = tokio::spawn(async move {
        let set = devin.read().await;
        assert_eq!(set["method"], "session/set_config_option");
        let kept = json!({"configOptions":mode("accept-edits", &["accept-edits", "ask"])});
        devin.answer(&set, kept).await;
        devin
    });
    let held = hold_in_ask(&mut session).await;
    assert!(matches!(held, Err(AcpError::EditorNotHeld)));
    drop(session);
    let mut devin = refusing.await.unwrap();
    let mut line = String::new();
    assert_eq!(devin.reader.read_line(&mut line).await.unwrap(), 0);

    let (mut session, _devin) = opened(&["accept-edits"]).await;
    let held = hold_in_ask(&mut session).await;
    assert!(matches!(held, Err(AcpError::EditorNotHeld)));
}

#[tokio::test]
async fn refuses_permissions_reads_json_and_stops_when_the_mode_changes() {
    timeout(Duration::from_secs(15), async {
        let offered: &[&str] = &["accept-edits", "ask"];
        let (mut session, mut devin) = opened(offered).await;
        let mock = tokio::spawn(async move {
            let set = devin.read().await;
            let ask = json!({"configOptions":mode("ask", offered)});
            devin.answer(&set, ask).await;

            let prompt = devin.read().await;
            assert_eq!(prompt["method"], "session/prompt");
            assert!(prompt["params"]["prompt"][0]["text"]
                .as_str()
                .unwrap()
                .contains("one JSON object"));
            devin
                .write(json!({"jsonrpc":"2.0","id":900,"method":"session/request_permission",
                    "params":{"sessionId":"devin","toolCall":{"toolCallId":"write"},
                        "options":[{"optionId":"once","kind":"allow_once","name":"Allow"}]}}))
                .await;
            let refused = devin.read().await;
            assert_eq!(refused["result"]["outcome"]["outcome"], "cancelled");
            devin
                .update(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text",
                    "text":"{\"message\":\"Renamed.\",\"edits\":[{\"old\":\"a\",\"new\":\"b\"}]}"}}))
                .await;
            devin.answer(&prompt, json!({"stopReason":"end_turn"})).await;

            devin.read().await;
            devin
                .update(json!({"sessionUpdate":"current_mode_update","currentModeId":"accept-edits"}))
                .await;
            devin
        });
        hold_in_ask(&mut session).await.unwrap();

        let mut manager = ManagementAgent::default();
        manager.set_editor_file("one", Some("a\n")).unwrap();
        let mut initial = State::new(ManagementProvider::Devin);
        initial.phase = Phase::Ready;
        initial.devin_editor = Some(DevinEditor::new(manager.editor_draft("one")));
        let generation = initial.generation.clone();
        let shared = Arc::new(Mutex::new(initial));
        let driver_shared = shared.clone();
        let (commands, receiver) = mpsc::channel(4);
        let task = tokio::spawn(async move {
            let ended = drive(&driver_shared, &mut session, receiver, None).await;
            assert!(matches!(ended, Err(AcpError::EditorNotHeld)));
        });
        manager.run = Some(Run {
            shared: shared.clone(),
            commands,
            task,
            persistence: None,
        });
        manager.prompt(&generation, "rename".into()).unwrap();
        while state(&shared).phase != Phase::Ready || manager.editor_proposal("one").is_none() {
            tokio::task::yield_now().await;
        }
        assert_eq!(manager.editor_problem("one"), None);
        manager.prompt(&generation, "again".into()).unwrap();
        let _devin = mock.await.unwrap();
        let run = manager.run.as_mut().unwrap();
        (&mut run.task).await.unwrap();
    })
    .await
    .unwrap();
}

#[test]
fn the_settings_of_the_editor_assistant_have_no_hooks_and_no_keys() {
    let own = r#"{"version":1,"model":"swe","max_tokens":9,"hooks":{"Stop":[]},
        "mcpServers":{"x":{"env":{"A":"b"}}},"apiKey":"sk-1",
        "providers":[{"name":"p","auth_token":"t","client_secret":"s"}],
        "read_config_from":{"claude":true}}"#;
    let copy: Value = serde_json::from_str(&settings_without_hooks(Some(own))).unwrap();
    assert_eq!(
        copy,
        json!({"version":1,"model":"swe","max_tokens":9,"providers":[{"name":"p"}],
            "read_config_from":{"claude":false,"cursor":false,"windsurf":false,"codex":false}})
    );
    for unreadable in [None, Some("// not JSON"), Some("[1]")] {
        let copy: Value = serde_json::from_str(&settings_without_hooks(unreadable)).unwrap();
        assert_eq!(copy["version"], 1);
        assert!(copy.get("hooks").is_none());
    }
}
