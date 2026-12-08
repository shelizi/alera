//! Run environment attacks in child test processes so concurrent tests never
//! observe mutated process-global environment variables.

use super::*;
use crate::terminal_host::protocol::{
    PROTOCOL_VERSION as HOST_PROTOCOL_VERSION, RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
    RUNTIME_HOST_CAPABILITY, RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
};
use alera_core::child_process::windowless_async_command;
use tokio::net::TcpListener;

fn global_test_tab(id: &str, workspace: &str) -> Value {
    json!({"id":id,"workspaceId":workspace,"kind":"terminal","title":"Agent",
        "payload":{"terminalSessionId":"foreign","agentTitleConversationId":"foreign-conversation","private":"not metadata"}})
}

#[tokio::test]
async fn agent_observations_reject_spoofed_environment_and_foreign_targets() {
    for scenario in [
        "missing",
        "forged",
        "swapped",
        "foreign-target",
        "same-workspace",
        "global-tabs",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        std::fs::write(
            dir.path().join("runtime-host.json"),
            serde_json::to_vec(&json!({
                "protocolVersion": HOST_PROTOCOL_VERSION,
                "port": listener.local_addr().unwrap().port(), "token": "test-host",
                "runtimeCapabilities": [RUNTIME_HOST_CAPABILITY, RUNTIME_HOST_BOOTSTRAP_CAPABILITY, RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY],
            }))
            .unwrap(),
        )
        .unwrap();
        let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let mut requests = Vec::new();
            let mut ui_replies: std::collections::HashMap<String, Value> =
                std::collections::HashMap::new();
            // Denied calls may fail locally before opening any connection.
            // Stop explicitly after the isolated child exits, instead of
            // waiting for a fixed number of RPC connections.
            loop {
                let (stream, _) = tokio::select! {
                    _ = &mut stop_rx => break,
                    accepted = listener.accept() => accepted.unwrap(),
                };
                let (reader, mut writer) = stream.into_split();
                let mut lines = BufReader::new(reader).lines();
                while let Some(line) = lines.next_line().await.unwrap() {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let kind = request["type"].as_str().unwrap();
                    requests.push(kind.to_string());
                    let payload = &request["payload"];
                    let authorized = payload["sessionId"] == "sender"
                        && payload["workspaceId"] == "workspace"
                        && payload["capability"] == "s".repeat(64);
                    let result = match kind {
                        "hello" => json!({}),
                        "agentControl.scope" => json!({
                            "authorized": authorized, "sessionId": "sender",
                            "workspaceId": "workspace", "crossWorkspace": false,
                        }),
                        // Deliberately reproduce the old live-handle check:
                        // a guessed foreign handle and workspace both exist.
                        "orchestration.terminalShow" => json!({
                            "handle":payload["handle"], "tabId":"foreign-tab",
                            "running": true, "workspaceId": if payload["handle"] == "foreign" {
                                "other-workspace"
                            } else { "workspace" },
                        }),
                        "orchestration.terminals" => json!({"items": [{
                            "handle": if payload["workspace"] == "other-workspace" {
                                "foreign"
                            } else { "recipient" },
                            "workspaceId": payload["workspace"],
                            "agentType": "codex", "agentState": "working",
                        }]}),
                        "uiControl.windows" => {
                            assert!(authorized);
                            json!({"windows":["native-one","native-two","native-unavailable"],"workspaceId":"workspace"})
                        }
                        "uiControl.request" => {
                            assert!(authorized);
                            let action = payload["action"].as_str().unwrap();
                            let window = payload["windowId"].as_str().unwrap();
                            let args = &payload["arguments"];
                            let workspace = if window == "native-one" {
                                "workspace"
                            } else {
                                "other-workspace"
                            };
                            let id = format!("gpui-editor:{window}:7");
                            let reply = match action {
                                "list_native_editor_tabs" if window == "native-unavailable" => {
                                    json!({"status":"failed","applied":false,"windowId":window,"errorCode":"ui_not_ready"})
                                }
                                "list_native_editor_tabs" => {
                                    assert!(args.as_object().unwrap().is_empty());
                                    let mut items = vec![
                                        json!({"instance":7,"title":"Same file","dirty":true}),
                                    ];
                                    if window == "native-two" {
                                        items.push(json!({"instance":7,"title":"Pinned file comparison","dirty":false,"kind":"gitFileCompare"}));
                                        items.push(json!({"instance":7,"title":"Branch range","dirty":false,"kind":"gitBranchCompare"}));
                                    }
                                    json!({"status":"applied","applied":true,"windowId":window,"workspaceId":"workspace",
                                        "editorResult":{"workspaceId":workspace,"items":items}})
                                }
                                "read_editor_tab" | "search_editor_tab" | "select_tab" => {
                                    assert_eq!(args["workspaceId"], workspace);
                                    assert_eq!(
                                        args["projectId"],
                                        if window == "native-one" {
                                            "project"
                                        } else {
                                            "other-project"
                                        }
                                    );
                                    let requested = args["tabId"].as_str().unwrap();
                                    let diff_id = format!("gpui-diff:{window}:7");
                                    let range_id = format!("gpui-range:{window}:7");
                                    let (id, text, dirty) =
                                        if requested == diff_id && window == "native-two" {
                                            (
                                                diff_id,
                                                "File: src/mcp.rs\n-old\n+immutable patch needle",
                                                false,
                                            )
                                        } else if requested == range_id && window == "native-two" {
                                            (
                                                range_id,
                                                "File: src/branch.rs\n+branch snapshot needle",
                                                false,
                                            )
                                        } else {
                                            assert_eq!(requested, id);
                                            (
                                                id,
                                                if window == "native-one" {
                                                    "first window"
                                                } else {
                                                    "before\n😀GPUI 未存檔內容"
                                                },
                                                true,
                                            )
                                        };
                                    let mut reply = json!({"status":"applied","applied":true,"windowId":window,"workspaceId":workspace,"tabId":id});
                                    if action == "read_editor_tab" {
                                        reply["editorResult"] =
                                            alera_core::mcp_editor::native_editor_read(
                                                text,
                                                dirty,
                                                args["offset"].as_u64().unwrap(),
                                                args["maxChars"].as_u64().unwrap(),
                                            )
                                            .unwrap();
                                    } else if action == "search_editor_tab" {
                                        reply["editorResult"] =
                                            alera_core::mcp_editor::native_editor_search(
                                                text,
                                                dirty,
                                                args["query"].as_str().unwrap(),
                                            )
                                            .unwrap();
                                    }
                                    reply
                                }
                                _ => panic!("unexpected mock UI command {action}"),
                            };
                            let request_id = format!("mock-{}", requests.len());
                            ui_replies.insert(request_id.clone(), reply);
                            json!({"requestId":request_id,"status":"accepted","applied":false})
                        }
                        "uiControl.status" => {
                            assert!(authorized);
                            ui_replies
                                .remove(payload["requestId"].as_str().unwrap())
                                .unwrap()
                        }
                        "workspace.listAll" => json!([
                            {"id":"workspace","projectId":"project","status":"active","name":"Caller"},
                            {"id":"other-workspace","projectId":"other-project","status":"active","name":"Other"},
                            {"id":"archived-workspace","projectId":"other-project","status":"active","archivedAt":"old"}
                        ]),
                        "tab.list" => match payload["workspaceId"].as_str().unwrap() {
                            "workspace" => {
                                json!([{"id":"caller-tab","workspaceId":"workspace","kind":"editor","title":"Source"}])
                            }
                            "other-workspace" => {
                                json!([global_test_tab("foreign-tab", "other-workspace")])
                            }
                            _ => panic!("archived workspace must not be queried"),
                        },
                        "tab.find" => {
                            let id = payload["id"].as_str().unwrap();
                            global_test_tab(
                                id,
                                if id == "archived-tab" {
                                    "archived-workspace"
                                } else {
                                    "other-workspace"
                                },
                            )
                        }
                        "agentControl.searchTabAgentHistory" => {
                            assert!(authorized);
                            assert_eq!(payload["sessionId"], "sender");
                            assert_eq!(payload["workspaceId"], "workspace");
                            assert_eq!(payload["tabId"], "foreign-tab");
                            assert_eq!(payload["targetWorkspaceId"], "other-workspace");
                            assert_eq!(payload["targetSessionId"], "foreign");
                            assert_eq!(payload["conversationId"], "foreign-conversation");
                            if payload["query"] == "indexed reply" {
                                json!({"available":true,"tabId":"foreign-tab","workspaceId":"other-workspace",
                                    "indexedMessages":0,"readBytes":0,"verifiedBytes":50,
                                    "hit":{"before":150,"message":{"role":"assistant","text":"indexed reply","timestamp":"2026-01-01T00:00:00Z"}}})
                            } else {
                                json!({"available":true,"tabId":"foreign-tab","workspaceId":"other-workspace",
                                    "indexedMessages":2,"readBytes":100,"verifiedBytes":0,"hit":null})
                            }
                        }
                        "agentHistory.messages" => {
                            assert_eq!(payload["workspaceId"], "other-workspace");
                            assert_eq!(payload["tabId"], "foreign-tab");
                            assert_eq!(payload["sessionId"], "foreign");
                            assert_eq!(payload["conversationId"], "foreign-conversation");
                            assert_eq!(payload["consentToReadMessages"], true);
                            match payload["before"].as_u64() {
                                None => {
                                    json!({"messages":[{"role":"assistant","text":"newest reply","toolInput":"must not leak"}],"hasMore":true,"nextBefore":100})
                                }
                                Some(100) => json!({"messages":[],"hasMore":true,"nextBefore":50}),
                                Some(50) => {
                                    json!({"messages":[{"role":"user","text":"請修正舊的編譯錯誤","timestamp":"2026-01-01T00:00:00Z"}],"hasMore":false,"nextBefore":null})
                                }
                                _ => panic!("unexpected native history cursor"),
                            }
                        }
                        "agentControl.searchTabTerminal" => {
                            assert!(authorized);
                            assert_eq!(payload["sessionId"], "sender");
                            assert_eq!(payload["workspaceId"], "workspace");
                            assert_eq!(payload["tabId"], "foreign-tab");
                            assert_eq!(payload["targetWorkspaceId"], "other-workspace");
                            let query = payload["query"].as_str().unwrap();
                            match query {
                                "PRIVATE-OUTPUT" => {
                                    json!({"available":true,"complete":true,"indexedPages":1,
                                    "baseCursor":0,"endCursor":14,"tabId":"foreign-tab","workspaceId":"other-workspace",
                                    "hit":{"cursor":0,"nextCursor":14,"text":"private-output"}})
                                }
                                "absent" => {
                                    json!({"available":true,"complete":true,"indexedPages":0,
                                    "baseCursor":0,"endCursor":14,"tabId":"foreign-tab","workspaceId":"other-workspace","hit":null})
                                }
                                _ => json!({"available":true,"complete":false,"indexedPages":1,
                                    "baseCursor":0,"endCursor":14,"tabId":"foreign-tab","workspaceId":"other-workspace","hit":null}),
                            }
                        }
                        "terminal.read" => {
                            json!({"handle":payload["sessionId"],"text":"private-output","running":true,"baseCursor":0,"cursor":0,"nextCursor":14,"truncated":false})
                        }
                        _ => panic!("unexpected request: {kind}"),
                    };
                    let mut reply = serde_json::to_vec(&json!({
                        "id": request["id"], "ok": true, "payload": result,
                    }))
                    .unwrap();
                    reply.push(b'\n');
                    writer.write_all(&reply).await.unwrap();
                }
            }
            requests
        });
        let mut command = windowless_async_command(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "mcp::agent_security_tests::agent_observation_child",
                "--nocapture",
            ])
            .env("ALERA_MCP_SECURITY_SCENARIO", scenario)
            .env("ALERA_MCP_SECURITY_RUNTIME", dir.path())
            .env(
                "ALERA_TERMINAL_HANDLE",
                if matches!(
                    scenario,
                    "foreign-target" | "same-workspace" | "global-tabs"
                ) {
                    "sender"
                } else {
                    "foreign"
                },
            )
            .env(
                "ALERA_WORKSPACE_ID",
                if matches!(
                    scenario,
                    "foreign-target" | "same-workspace" | "global-tabs"
                ) {
                    "workspace"
                } else {
                    "other-workspace"
                },
            )
            .env_remove("ALERA_MCP_UI_TOKEN")
            .kill_on_drop(true);
        match scenario {
            "forged" => {
                command.env("ALERA_MCP_UI_TOKEN", "x".repeat(64));
            }
            "swapped" | "foreign-target" | "same-workspace" | "global-tabs" => {
                command.env("ALERA_MCP_UI_TOKEN", "s".repeat(64));
            }
            _ => {}
        }
        let output = tokio::time::timeout(Duration::from_secs(30), command.output())
            .await
            .unwrap()
            .unwrap();
        assert!(
            output.status.success(),
            "{scenario}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let _ = stop_tx.send(());
        let requests = tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .unwrap()
            .unwrap();
        if matches!(scenario, "missing" | "forged" | "swapped") {
            assert!(
                requests
                    .iter()
                    .all(|kind| matches!(kind.as_str(), "hello" | "agentControl.scope")),
                "denied callers must not query inventory or output: {requests:?}"
            );
        }
        if scenario == "foreign-target" {
            assert!(!requests.iter().any(|kind| kind == "terminal.read"));
        }
        if scenario == "global-tabs" {
            assert!(requests.iter().any(|kind| kind == "agentHistory.messages"));
            assert!(!requests
                .iter()
                .any(|kind| kind == "agentControl.send" || kind == "terminal.write"));
        }
    }
}

#[tokio::test]
async fn agent_observation_child() {
    let Ok(scenario) = std::env::var("ALERA_MCP_SECURITY_SCENARIO") else {
        return;
    };
    let runtime = RuntimeDirArgs {
        runtime_dir: Some(std::env::var("ALERA_MCP_SECURITY_RUNTIME").unwrap()),
    };
    if scenario == "global-tabs" {
        let mut host = None;
        let list = execute_tool("alera.list_tabs", &json!({}), &runtime, &mut host)
            .await
            .unwrap();
        let items = list["items"].as_array().unwrap();
        assert_eq!(items.len(), 6);
        assert!(items
            .iter()
            .any(|tab| tab["tabId"] == "foreign-tab" && tab["projectId"] == "other-project"));
        assert!(items.iter().all(|tab| tab.get("payload").is_none()));
        assert!(items
            .iter()
            .any(|tab| tab["tabId"] == "gpui-editor:native-one:7"
                && tab["workspaceId"] == "workspace"));
        assert!(items
            .iter()
            .any(|tab| tab["tabId"] == "gpui-editor:native-two:7"
                && tab["workspaceId"] == "other-workspace"));
        assert_eq!(list["unavailableNativeWindows"], 1);
        let native = execute_tool(
            "alera.read_tab",
            &json!({"tabId":"gpui-editor:native-two:7","offset":7,"maxChars":4}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(native["source"], "editor");
        assert_eq!(native["page"]["text"], "😀GPU");
        assert_eq!(native["page"]["dirty"], true);
        assert_eq!(native["tab"]["projectId"], "other-project");
        let matches = execute_tool(
            "alera.search_tabs",
            &json!({"query":"gpui 未存檔內容","source":"editor","workspaceId":"other-workspace"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(
            matches["items"][0]["tab"]["tabId"],
            "gpui-editor:native-two:7"
        );
        assert_eq!(matches["items"][0]["line"], 2);
        assert_eq!(matches["items"][0]["column"], 2);
        assert_eq!(matches["items"][0]["windowId"], "native-two");
        let focus = execute_tool("alera.select_tab",&json!({"tabId":"gpui-editor:native-two:7","workspaceId":"other-workspace","projectId":"other-project"}),&runtime,&mut host).await.unwrap();
        assert_eq!(focus["windowId"], "native-two");
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"gpui-editor:native-two:8"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"gpui-editor:native-two:7","windowId":"native-one"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool("alera.select_tab",&json!({"tabId":"gpui-editor:native-two:7","workspaceId":"other-workspace","projectId":"other-project","windowId":"native-one"}),&runtime,&mut host).await.is_err());

        let diff_id = "gpui-diff:native-two:7";
        let range_id = "gpui-range:native-two:7";
        assert!(items
            .iter()
            .any(|tab| tab["tabId"] == diff_id && tab["kind"] == "gitDiff"));
        assert!(items
            .iter()
            .any(|tab| tab["tabId"] == range_id && tab["kind"] == "gitDiff"));
        let diff = execute_tool(
            "alera.read_tab",
            &json!({"tabId":diff_id}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(diff["source"], "gitDiff");
        assert_eq!(diff["coverage"], "loadedDiffSnapshot");
        assert!(diff["page"]["text"]
            .as_str()
            .unwrap()
            .contains("+immutable patch needle"));
        assert_eq!(diff["page"]["dirty"], false);
        let matches = execute_tool(
            "alera.search_tabs",
            &json!({"query":"snapshot needle","source":"gitDiff","workspaceId":"other-workspace"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(matches["items"].as_array().unwrap().len(), 1);
        assert_eq!(matches["items"][0]["tab"]["tabId"], range_id);
        assert_eq!(matches["items"][0]["source"], "gitDiff");
        assert_eq!(matches["items"][0]["coverage"], "loadedDiffSnapshot");
        let focus = execute_tool(
            "alera.select_tab",
            &json!({"tabId":diff_id,"workspaceId":"other-workspace","projectId":"other-project"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(focus["tabId"], diff_id);
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":diff_id,"source":"editor"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"gpui-diff:native-two:8"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        let filtered = execute_tool(
            "alera.list_tabs",
            &json!({"workspaceId":"other-workspace"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(filtered["items"].as_array().unwrap().len(), 4);
        let read = execute_tool(
            "alera.read_tab",
            &json!({"tabId":"foreign-tab","source":"agentHistory","maxMessages":2}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(read["tab"]["projectId"], "other-project");
        assert_eq!(read["page"]["messages"][0]["text"], "newest reply");
        assert!(read["page"]["messages"][0].get("toolInput").is_none());
        assert_eq!(read["page"]["nextBefore"], 100);
        let indexed = execute_tool(
            "alera.search_tabs",
            &json!({"query":"indexed reply","source":"agentHistory"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(indexed["items"][0]["source"], "agentHistory");
        assert_eq!(indexed["items"][0]["before"], 150);
        assert_eq!(indexed["items"][0]["role"], "assistant");
        assert_eq!(indexed["historyIndexHits"], 1);
        assert_eq!(indexed["scannedHistoryPages"], 0);
        assert_eq!(indexed["historyIndexReadBytes"], 0);
        assert_eq!(indexed["historyIndexVerifiedBytes"], 50);
        let first = execute_tool(
            "alera.search_tabs",
            &json!({"query":"舊的編譯錯誤","source":"agentHistory"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert!(first["items"].as_array().unwrap().is_empty());
        assert_eq!(first["truncated"], true);
        assert_eq!(first["nextAfterTabId"], "foreign-tab");
        assert_eq!(first["nextSource"], "agentHistory");
        assert_eq!(first["nextBeforeCursor"], 50);
        assert_eq!(first["historyIndexHits"], 0);
        assert_eq!(first["scannedHistoryPages"], 2);
        assert_eq!(first["indexedHistoryMessages"], 2);
        let second = execute_tool("alera.search_tabs", &json!({"query":"舊的編譯錯誤","source":"agentHistory","afterTabId":first["nextAfterTabId"],"resumeSource":first["nextSource"],"beforeCursor":first["nextBeforeCursor"]}), &runtime, &mut host).await.unwrap();
        assert_eq!(second["items"][0]["tab"]["tabId"], "foreign-tab");
        assert_eq!(second["items"][0]["source"], "agentHistory");
        assert_eq!(second["items"][0]["role"], "user");
        assert_eq!(second["items"][0]["before"], 50);
        assert_eq!(second["truncated"], false);
        let terminal = execute_tool(
            "alera.read_tab",
            &json!({"tabId":"foreign-tab"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(terminal["output"]["text"], "private-output");
        let search = execute_tool(
            "alera.search_tabs",
            &json!({"query":"PRIVATE-OUTPUT","source":"terminal"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(search["items"][0]["tab"]["tabId"], "foreign-tab");
        assert_eq!(search["items"][0]["source"], "retainedTerminalOutput");
        assert_eq!(search["terminalIndexHits"], 1);
        assert_eq!(search["scannedTerminalPages"], 0);
        let miss = execute_tool(
            "alera.search_tabs",
            &json!({"query":"absent","source":"terminal"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert!(miss["items"].as_array().unwrap().is_empty());
        assert_eq!(miss["terminalIndexCompleteMisses"], 1);
        assert_eq!(miss["scannedTerminalPages"], 0);
        let partial = execute_tool(
            "alera.search_tabs",
            &json!({"query":"output","source":"terminal"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(partial["items"][0]["source"], "retainedTerminalOutput");
        assert_eq!(partial["terminalIndexHits"], 0);
        assert_eq!(partial["scannedTerminalPages"], 1);
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"bad-tab"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"archived-tab","source":"agentHistory"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        // The new read-only tools do not alter the legacy Agent control scope.
        assert!(execute_tool(
            "alera.read_agent_output",
            &json!({"handle":"foreign"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        return;
    }
    if matches!(scenario.as_str(), "missing" | "forged" | "swapped") {
        for (tool, args) in [
            ("alera.list_tabs", json!({})),
            (
                "alera.read_tab",
                json!({"tabId":"foreign-tab","source":"agentHistory"}),
            ),
            (
                "alera.search_tabs",
                json!({"query":"secret","source":"agentHistory"}),
            ),
        ] {
            assert!(execute_tool(tool, &args, &runtime, &mut None)
                .await
                .is_err());
        }
    }
    for name in [
        "alera.search_agents",
        "alera.get_agent_activity",
        "alera.read_agent_output",
    ] {
        let args = if name == "alera.search_agents" {
            json!({})
        } else {
            json!({"handle": if scenario == "same-workspace" { "recipient" } else { "foreign" }})
        };
        let result = execute_tool(name, &args, &runtime, &mut None).await;
        if scenario == "same-workspace"
            || (scenario == "foreign-target" && name == "alera.search_agents")
        {
            let value = result.unwrap();
            assert!(!value.to_string().contains("foreign"));
        } else {
            assert!(
                result.is_err(),
                "{name} leaked cross-workspace data for {scenario}: {result:?}"
            );
        }
    }
}
