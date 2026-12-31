use super::*;

#[tokio::test]
async fn management_permission_review_roundtrips_exact_acp_response() {
    use crate::management_acp_transport::AcpWire;
    use tokio::io::{duplex, split, AsyncBufReadExt, AsyncWriteExt, BufReader};

    async fn read_rpc<R: AsyncRead + Unpin>(reader: &mut BufReader<R>) -> Value {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).await.unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }

    async fn write_rpc<W: AsyncWrite + Unpin>(writer: &mut W, message: Value) {
        writer
            .write_all(format!("{}\n", message).as_bytes())
            .await
            .unwrap();
    }

    timeout(Duration::from_secs(15), async {
        let (client, adapter) = duplex(65536);
        let (read, write) = split(client);
        let (adapter_read, mut adapter_write) = split(adapter);
        let mut adapter_read = BufReader::new(adapter_read);
        let mock = tokio::spawn(async move {
            let init = read_rpc(&mut adapter_read).await;
            assert_eq!(init["method"], "initialize");
            write_rpc(
                &mut adapter_write,
                json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}}),
            )
            .await;
            let new = read_rpc(&mut adapter_read).await;
            assert_eq!(new["method"], "session/new");
            write_rpc(
                &mut adapter_write,
                json!({"jsonrpc":"2.0","id":new["id"],"result":{"sessionId":"native-test"}}),
            )
            .await;

            // Reuse the same toolCallId across two turns, as real ACP
            // adapters may do. The second review must use new evidence.
            for changed in [false, true] {
                let prompt = read_rpc(&mut adapter_read).await;
                assert_eq!(prompt["method"], "session/prompt");
                let request_id = if changed { 12 } else { 11 };
                write_rpc(
                    &mut adapter_write,
                    json!({
                        "jsonrpc":"2.0","method":"session/update","params":{
                            "sessionId":"native-test","update":{
                                "sessionUpdate":"tool_call","toolCallId":"call",
                                "title":"diagnostic_ping","rawInput":{"turn":request_id}
                            }
                        }
                    }),
                )
                .await;
                write_rpc(
                    &mut adapter_write,
                    json!({
                        "jsonrpc":"2.0","id":request_id,"method":"session/request_permission",
                        "params":{"sessionId":"native-test","toolCall":{"toolCallId":"call"},
                            "options":[
                                {"optionId":"once","kind":"allow_once","name":"Allow once"},
                                {"optionId":"always","kind":"allow_always","name":"Always allow"}
                            ]}
                    }),
                )
                .await;
                if changed {
                    write_rpc(
                        &mut adapter_write,
                        json!({
                            "jsonrpc":"2.0","method":"session/update","params":{
                                "sessionId":"native-test","update":{
                                    "sessionUpdate":"tool_call_update","toolCallId":"call",
                                    "rawInput":{"turn":99}
                                }
                            }
                        }),
                    )
                    .await;
                }
                let reply = read_rpc(&mut adapter_read).await;
                assert_eq!(
                    reply,
                    json!({
                        "jsonrpc":"2.0","id":request_id,"result":{"outcome":
                            if changed { json!({"outcome":"cancelled"}) }
                            else { json!({"outcome":"selected","optionId":"always"}) }
                        }
                    })
                );
                write_rpc(
                    &mut adapter_write,
                    json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}}),
                )
                .await;
            }
            let mut line = String::new();
            assert_eq!(adapter_read.read_line(&mut line).await.unwrap(), 0);
        });

        let mut session = AcpSession::initialize(AcpWire::new(read, write), "test")
            .await
            .unwrap();
        session
            .open(&std::env::current_dir().unwrap(), &[], None)
            .await
            .unwrap();
        let mut initial = State::new(ManagementProvider::Devin);
        initial.phase = Phase::Ready;
        let generation = initial.generation.clone();
        let shared = Arc::new(Mutex::new(initial));
        let driver_shared = shared.clone();
        let (commands, receiver) = mpsc::channel(4);
        let task = tokio::spawn(async move {
            drive(&driver_shared, &mut session, receiver, None)
                .await
                .unwrap();
        });
        let mut manager = ManagementAgent {
            run: Some(Run {
                shared,
                commands,
                task,
                persistence: None,
            }),
            ..Default::default()
        };

        let mut previous_turn: Option<String> = None;
        for changed in [false, true] {
            let turn = manager.prompt(&generation, "diagnostic".into()).unwrap()["turnId"]
                .as_str()
                .unwrap()
                .to_owned();
            let review = loop {
                let status = manager.status();
                let pending = &status["permissions"][0];
                let reason = if changed {
                    "toolEvidenceChanged"
                } else {
                    "ready"
                };
                if pending["review"]["reason"] == reason {
                    break pending.clone();
                }
                tokio::task::yield_now().await;
            };
            let key = review["key"].as_str().unwrap();
            assert_eq!(review["review"]["toolCall"]["title"], "diagnostic_ping");
            assert_eq!(
                review["review"]["toolCall"]["rawInput"]["turn"],
                if changed { 12 } else { 11 }
            );
            if let Some(old) = &previous_turn {
                assert_eq!(
                    manager.permission(&generation, old, key, None),
                    Err(ManagerError::Stale)
                );
            }
            if changed {
                assert_eq!(
                    manager.permission(&generation, &turn, key, Some("always".into())),
                    Err(ManagerError::Input)
                );
                assert_eq!(
                    manager.permission(&generation, &turn, key, Some("once".into())),
                    Err(ManagerError::Input)
                );
                manager.permission(&generation, &turn, key, None).unwrap();
            } else {
                assert_eq!(
                    review["review"]["selectableOptionIds"],
                    json!(["once", "always"])
                );
                manager
                    .permission(&generation, &turn, key, Some("always".into()))
                    .unwrap();
            }
            while manager.status()["phase"] != "ready" {
                tokio::task::yield_now().await;
            }
            assert_eq!(manager.status()["permissions"], json!([]));
            previous_turn = Some(turn);
        }
        manager.stop(&generation).unwrap();
        let mut run = manager.run.take().unwrap();
        (&mut run.task).await.unwrap();
        mock.await.unwrap();
    })
    .await
    .expect("bounded ACP permission roundtrip");
}
