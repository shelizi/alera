use super::*;

#[tokio::test]
async fn management_history_checkpoint_filters_replay_and_raw_tool_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let mut s = State::new(ManagementProvider::Claude);
    let gen = s.generation.clone();
    store
        .create_management_session(&id, ManagementProvider::Claude, "test", true)
        .await
        .unwrap();
    store
        .begin_management_native_open(&id, &gen, None)
        .await
        .unwrap();
    store
        .bind_management_native_session(&id, &gen, "native", true)
        .await
        .unwrap();
    s.native_bound = true;
    s.push(json!({"kind":"update","replay":true,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old replay"}}}));
    s.push(json!({"kind":"userPrompt","text":"new prompt"}));
    let call = json!({"sessionUpdate":"tool_call","toolCallId":"inspect","title":"Inspect","kind":"read","status":"completed",
        "content":[{"type":"content","content":{"type":"text","text":"private result"}},{"type":"diff","path":"a.txt","newText":"private line"}],
        "rawInput":{"secret":"private argument"},"rawOutput":{"secret":"private output"}});
    s.prompted();
    let call = s.digest(call, false).unwrap();
    s.push(call);
    s.push(json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"reply"}}}));
    let shared = Arc::new(Mutex::new(s));
    let persistence = SessionPersistence {
        store: store.clone(),
        id: id.clone(),
        gate: Arc::new(tokio::sync::Mutex::new(())),
        choices: None,
        folder: PathBuf::new(),
    };
    flush_history(&shared, &persistence).await.unwrap();
    flush_history(&shared, &persistence).await.unwrap();
    assert_eq!(state(&shared).saved_cursor, 4);
    let page = store.management_history_page(&id, 0, 64).await.unwrap();
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert!(!page.to_string().contains("old replay"));
    assert!(!page.to_string().contains("rawInput"));
    assert!(!page.to_string().contains("private "));
    assert_eq!(items[1]["event"]["update"]["files"][0]["path"], "a.txt");
    updates::save_details(&shared, &persistence).await;
    let detail = store
        .management_tool_detail(&id, &gen, "inspect")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(detail.output.as_deref(), Some("private result"));
    assert!(detail.input.unwrap().contains("private argument"));
    assert_eq!(detail.diffs[0].patch, "@@ -0,0 +1 @@\n+private line\n");
    assert_eq!(items[1]["event"]["update"]["toolKind"], "read");
    assert_eq!(
        items[1]["event"]["update"]["resultSummary"],
        json!({"text":1,"diff":1,"terminal":0,"other":0})
    );
    assert_eq!(items[1]["event"]["update"]["rawOutputReported"], true);
    assert_eq!(items[2]["event"]["update"]["content"]["text"], "reply");
}

#[tokio::test]
async fn management_auto_title_roundtrips_setup_and_live_acp_metadata() {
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
    fn title_update(native: &str, title: &str) -> Value {
        json!({"jsonrpc":"2.0","method":"session/update","params":{
            "sessionId":native,"update":{"sessionUpdate":"session_info_update","title":title}
        }})
    }

    // Only against a hang: the four databases are slow on a busy disk.
    timeout(Duration::from_secs(120), async {
        for early in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
            let id = uuid::Uuid::new_v4().to_string();
            let mut initial = State::new(ManagementProvider::Claude);
            let generation = initial.generation.clone();
            store
                .create_management_session(&id, ManagementProvider::Claude, "New session", true)
                .await
                .unwrap();
            store
                .begin_management_native_open(&id, &generation, None)
                .await
                .unwrap();
            let persistence = SessionPersistence {
                store: store.clone(),
                id: id.clone(),
                gate: Arc::new(tokio::sync::Mutex::new(())),
                choices: None,
                folder: PathBuf::new(),
            };

            let (client, adapter) = duplex(65536);
            let (read, write) = split(client);
            let (adapter_read, mut adapter_write) = split(adapter);
            let expected_title = if early {
                "專案設定檢查"
            } else {
                "Live title"
            };
            let mock = tokio::spawn(async move {
                let mut reader = BufReader::new(adapter_read);
                let init = read_rpc(&mut reader).await;
                assert_eq!(init["method"], "initialize");
                write_rpc(
                    &mut adapter_write,
                    json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}}),
                )
                .await;
                let new = read_rpc(&mut reader).await;
                assert_eq!(new["method"], "session/new");
                if early {
                    // Setup can contain several metadata notifications.
                    // Invalid and placeholder titles do not consume naming.
                    for title in [
                        "New session",
                        " ",
                        "invalid\u{7f}",
                        expected_title,
                        "Ignored second title",
                    ] {
                        write_rpc(&mut adapter_write, title_update("native-title", title)).await;
                    }
                }
                write_rpc(
                    &mut adapter_write,
                    json!({"jsonrpc":"2.0","id":new["id"],"result":{"sessionId":"native-title"}}),
                )
                .await;
                (reader, adapter_write)
            });
            let mut session = AcpSession::initialize(AcpWire::new(read, write), "test")
                .await
                .unwrap();
            let updates = session.open(dir.path(), &[], None).await.unwrap();
            let (_adapter_read, mut adapter_write) = mock.await.unwrap();
            // Exercise the same setup binding path used by run_process.
            bind_opened_management_session(&persistence, &generation, &session, &updates)
                .await
                .unwrap();
            let record = store.management_session(&id).await.unwrap().unwrap();
            assert_eq!(record.native_session_id.as_deref(), Some("native-title"));
            assert_eq!(
                record.title,
                if early { expected_title } else { "New session" }
            );
            assert_eq!(record.revision, if early { 1 } else { 0 });

            initial.management_session_id = Some(id.clone());
            initial.native_session_id = Some("native-title".into());
            initial.native_bound = true;
            initial.phase = Phase::Ready;
            let shared = Arc::new(Mutex::new(initial));
            let driver_shared = shared.clone();
            let driver_persistence = persistence.clone();
            let (_commands, receiver) = mpsc::channel(4);
            let driver = tokio::spawn(async move {
                drive(
                    &driver_shared,
                    &mut session,
                    receiver,
                    Some(&driver_persistence),
                )
                .await
            });
            // When no title was emitted during setup, a live notification
            // must still name the same durable conversation.
            write_rpc(
                &mut adapter_write,
                title_update("native-title", expected_title),
            )
            .await;
            while state(&shared).cursor < 1 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let named = store.management_session(&id).await.unwrap().unwrap();
            assert_eq!(named.title, expected_title);
            assert_eq!(named.revision, 1);
            let manual = store
                .update_management_session(&id, named.revision, "New session", false, false)
                .await
                .unwrap();
            write_rpc(
                &mut adapter_write,
                title_update("native-title", "Late title"),
            )
            .await;
            while state(&shared).cursor < 2 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            assert_eq!(
                store.management_session(&id).await.unwrap().unwrap(),
                manual
            );
            // The ACP transport must reject metadata from another native
            // session before it reaches the durable naming path.
            write_rpc(
                &mut adapter_write,
                title_update("other-native-session", "Foreign title"),
            )
            .await;
            assert!(matches!(
                driver.await.unwrap(),
                Err(AcpError::UnexpectedResponse)
            ));
            let reopened = RuntimeStore::open(dir.path()).await.unwrap();
            assert_eq!(
                reopened.management_session(&id).await.unwrap().unwrap(),
                manual
            );
        }
    })
    .await
    .expect("bounded ACP title metadata roundtrip");
}
