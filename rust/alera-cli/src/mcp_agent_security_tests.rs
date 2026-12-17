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
                            json!({"windows":["native-one","native-two","native-unavailable","classic-one","classic-two"],"workspaceId":"workspace"})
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
                                        items.push(json!({"instance":7,"title":"Original revision","dirty":false,"kind":"gitOriginal"}));
                                        items.push(json!({"instance":7,"title":"Pinned three-way","dirty":false,"kind":"gitConflictCompare"}));
                                        items.push(json!({"instance":7,"title":"Git Graph","dirty":false,"kind":"gitHistory"}));
                                    }
                                    json!({"status":"applied","applied":true,"windowId":window,"workspaceId":"workspace",
                                        "editorResult":{"workspaceId":workspace,"items":items}})
                                }
                                "read_editor_tab" | "search_editor_tab" if window.starts_with("classic-") && args["tabId"].as_str().is_some_and(|id| id.starts_with("z-editor-")) => {
                                    assert_eq!(args["workspaceId"], "other-workspace");
                                    assert_eq!(args["projectId"], "other-project");
                                    let id = args["tabId"].as_str().unwrap();
                                    let snapshot = match id {
                                        "z-editor-unmounted" if args["previewFallback"] == true => Some(("saved editor needle", false)),
                                        "z-editor-draft" if args["previewFallback"] == true => Some(("recovered scratch needle", true)),
                                        "z-editor-dirty-priority" => Some(if window == "classic-one" { ("older saved text",false) } else { ("newer unsaved needle",true) }),
                                        "z-editor-conflict" => Some((if window == "classic-one" { "unsaved one" } else { "unsaved two" },true)),
                                        "z-editor-loading" if window == "classic-one" => Some(("older saved text",false)),
                                        _ => None,
                                    };
                                    if let Some((text, dirty)) = snapshot {
                                        let result = if action == "read_editor_tab" {
                                            alera_core::mcp_editor::native_editor_read(text,dirty,args["offset"].as_u64().unwrap(),args["maxChars"].as_u64().unwrap()).unwrap()
                                        } else {
                                            alera_core::mcp_editor::native_editor_search(text,dirty,args["query"].as_str().unwrap()).unwrap()
                                        };
                                        json!({"status":"applied","applied":true,"windowId":window,"workspaceId":workspace,"tabId":id,"editorResult":result})
                                    } else {
                                        json!({"status":"failed","applied":false,"windowId":window,"errorCode":if id == "z-editor-loading" { "ui_not_ready" } else { "preview_unmounted" }})
                                    }
                                }
                                "read_editor_tab" | "search_editor_tab" if window == "classic-two" || (window == "classic-one" && args["tabId"] == "caller-tab") => {
                                    json!({"status":"failed","applied":false,"windowId":window,"errorCode":"workspace_missing"})
                                }
                                "read_editor_tab" | "search_editor_tab" if window == "classic-one" && matches!(args["tabId"].as_str(), Some("z-git-unmounted-history" | "z-git-unmounted-diff")) => {
                                    assert_eq!(args["workspaceId"], "other-workspace");
                                    assert_eq!(args["projectId"], "other-project");
                                    if args["previewFallback"] != true {
                                        json!({"status":"failed","applied":false,"windowId":window,"errorCode":"preview_unmounted"})
                                    } else {
                                        let text = if args["tabId"] == "z-git-unmounted-history" { "Commit: abc123\nMessage: queried history needle" } else { "File: example.txt\n+queried diff needle" };
                                        let result = if action == "read_editor_tab" {
                                            alera_core::mcp_editor::native_editor_read(text,false,args["offset"].as_u64().unwrap(),args["maxChars"].as_u64().unwrap()).unwrap()
                                        } else if args["tabId"] == "z-git-unmounted-history" {
                                            let revision = "0123456789abcdef0123456789abcdef";
                                            let anchor = "abcdef0123456789abcdef0123456789";
                                            let cursor = args["gitCursor"].as_str().unwrap();
                                            let query = args["query"].as_str().unwrap();
                                            if query == "queried history needle" && cursor == "start" {
                                                json!({"found":true,"dirty":false,"revision":revision,"startUnit":1,"scannedUnits":1,"nextGitCursor":null,"unitNumber":1,"commitId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","snippet":query,"line":1,"column":1})
                                            } else if query == "late queried commit" && cursor == "start" {
                                                json!({"found":false,"dirty":false,"revision":revision,"startUnit":1,"scannedUnits":32,"nextGitCursor":format!("{revision}:33:{anchor}")})
                                            } else if query == "late queried commit" && cursor == format!("{revision}:33:{anchor}") {
                                                json!({"found":true,"dirty":false,"revision":revision,"startUnit":33,"scannedUnits":9,"nextGitCursor":null,"unitNumber":41,"commitId":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","snippet":query,"line":1,"column":1})
                                            } else {
                                                json!({"found":false,"dirty":false,"revision":revision,"startUnit":1,"scannedUnits":1,"nextGitCursor":null})
                                            }
                                        } else {
                                            let revision = "1234567890abcdef1234567890abcdef";
                                            let anchor = "abcdef0123456789abcdef0123456789";
                                            let cursor = args["gitDiffCursor"].as_str().unwrap();
                                            let query = args["query"].as_str().unwrap();
                                            if query == "queried diff needle" && cursor == "start" {
                                                json!({"found":true,"dirty":false,"revision":revision,"startUnit":1,"scannedUnits":1,"unitCount":1,"incompleteUnits":0,"nextGitDiffCursor":null,"unitNumber":1,"filePath":"example.txt","snippet":query,"line":1,"column":1})
                                            } else if matches!(query, "late diff needle" | "absent diff needle") && cursor == "start" {
                                                json!({"found":false,"dirty":false,"revision":revision,"startUnit":1,"scannedUnits":8,"unitCount":12,"incompleteUnits":1,"nextGitDiffCursor":format!("{revision}:9:{anchor}:1")})
                                            } else if query == "late diff needle" && cursor == format!("{revision}:9:{anchor}:1") {
                                                json!({"found":true,"dirty":false,"revision":revision,"startUnit":9,"scannedUnits":3,"unitCount":12,"incompleteUnits":1,"nextGitDiffCursor":null,"unitNumber":11,"filePath":"nested/late.txt","snippet":query,"line":2,"column":1})
                                            } else if query == "absent diff needle" && cursor == format!("{revision}:9:{anchor}:1") {
                                                json!({"found":false,"dirty":false,"revision":revision,"startUnit":9,"scannedUnits":4,"unitCount":12,"incompleteUnits":1,"nextGitDiffCursor":null})
                                            } else {
                                                json!({"found":false,"dirty":false,"revision":revision,"startUnit":1,"scannedUnits":1,"unitCount":1,"incompleteUnits":0,"nextGitDiffCursor":null})
                                            }
                                        };
                                        json!({"status":"applied","applied":true,"windowId":window,"workspaceId":workspace,"tabId":args["tabId"],"editorResult":result})
                                    }
                                }
                                "read_editor_tab" | "search_editor_tab" if window == "classic-one" && args["tabId"] == "markdown-unmounted-tab" => {
                                    assert_eq!(args["workspaceId"], "other-workspace");
                                    assert_eq!(args["projectId"], "other-project");
                                    if args["previewFallback"] != true {
                                        json!({"status":"failed","applied":false,"windowId":window,"errorCode":"preview_unmounted"})
                                    } else {
                                        let text = "# Unmounted\nregistered file needle";
                                        let result = if action == "read_editor_tab" {
                                            alera_core::mcp_editor::native_editor_read(text,false,args["offset"].as_u64().unwrap(),args["maxChars"].as_u64().unwrap()).unwrap()
                                        } else {
                                            alera_core::mcp_editor::native_editor_search(text,false,args["query"].as_str().unwrap()).unwrap()
                                        };
                                        json!({"status":"applied","applied":true,"windowId":window,"workspaceId":workspace,"tabId":"markdown-unmounted-tab","editorResult":result})
                                    }
                                }
                                "read_editor_tab" | "search_editor_tab" if window == "classic-one" && args["tabId"] == "pdf-unmounted-tab" => {
                                    assert_eq!(args["workspaceId"], "other-workspace");
                                    assert_eq!(args["projectId"], "other-project");
                                    if args["previewFallback"] != true {
                                        json!({"status":"failed","applied":false,"windowId":window,"errorCode":"preview_unmounted"})
                                    } else if action == "read_editor_tab" {
                                        let text = "[Opened PDF text: 2 of 2 pages; no OCR]\n--- PDF page 1 ---\nheadless source";
                                        let result = alera_core::mcp_editor::native_editor_read(text,false,args["offset"].as_u64().unwrap(),args["maxChars"].as_u64().unwrap()).unwrap();
                                        json!({"status":"applied","applied":true,"windowId":window,"workspaceId":workspace,"tabId":"pdf-unmounted-tab","editorResult":result})
                                    } else {
                                        let revision = "abcdef0123456789abcdef0123456789";
                                        let cursor = args["pdfCursor"].as_str().unwrap();
                                        let query = args["query"].as_str().unwrap();
                                        let page_count = if query == "headless late needle" { 145 } else { 2 };
                                        let start = if cursor == "start" { Some(1u64) } else {
                                            cursor.strip_prefix(revision).and_then(|s| s.strip_prefix(':')).and_then(|s| s.parse().ok())
                                        };
                                        if let Some(start) = start.filter(|n| *n > 0 && *n <= page_count) {
                                            let end = (start + 15).min(page_count);
                                            let mut result = json!({"found":false,"dirty":false,"revision":revision,
                                                "startPage":start,"scannedPages":end-start+1,"pageCount":page_count,
                                                "nextPdfCursor":(end<page_count).then(||format!("{revision}:{}",end+1))});
                                            if query == "headless late needle" && end == 145 {
                                                result["found"] = json!(true);
                                                result["pageNumber"] = json!(145);
                                                result["snippet"] = json!(query);
                                                result["line"] = json!(1);
                                                result["column"] = json!(1);
                                            }
                                            json!({"status":"applied","applied":true,"windowId":window,"workspaceId":workspace,"tabId":"pdf-unmounted-tab","editorResult":result})
                                        } else {
                                            json!({"status":"failed","applied":false,"windowId":window,"errorCode":"ui_not_ready"})
                                        }
                                    }
                                }
                                "read_editor_tab" | "search_editor_tab" | "select_tab"
                                    if window == "classic-one" =>
                                {
                                    assert_eq!(args["workspaceId"], "other-workspace");
                                    assert_eq!(args["projectId"], "other-project");
                                    let tab_id = args["tabId"].as_str().unwrap();
                                    assert!(matches!(
                                        tab_id,
                                        "markdown-tab" | "pdf-tab" | "history-tab"
                                    ));
                                    let dirty = tab_id == "markdown-tab";
                                    let text = if dirty {
                                        "# Preview\n😀 loaded markdown needle"
                                    } else if tab_id == "history-tab" {
                                        "[Loaded Git History rows]\nCommit: abc123\nSubject: loaded graph needle"
                                    } else {
                                        "[Opened PDF text: 2 of 2 pages; no OCR]\n--- PDF page 1 ---\nfirst page\n--- PDF page 2 ---\npdf second page needle"
                                    };
                                    let mut reply = json!({"status":"applied","applied":true,"windowId":window,"workspaceId":workspace,"tabId":tab_id});
                                    if action == "read_editor_tab" {
                                        reply["editorResult"] =
                                            alera_core::mcp_editor::native_editor_read(
                                                text,
                                                dirty,
                                                args["offset"].as_u64().unwrap(),
                                                args["maxChars"].as_u64().unwrap(),
                                            )
                                            .unwrap();
                                    } else if action == "search_editor_tab" && tab_id == "pdf-tab" {
                                        let revision = "0123456789abcdef0123456789abcdef";
                                        let cursor = args["pdfCursor"].as_str().unwrap();
                                        let query = args["query"].as_str().unwrap();
                                        let start = if cursor == "start" { Some(1u64) } else {
                                            cursor.strip_prefix(revision).and_then(|s| s.strip_prefix(':')).and_then(|s| s.parse().ok())
                                        };
                                        let page_count = if query == "pdf late needle" || query == "pdf absent long" { 145 } else { 2 };
                                        if let Some(start) = start.filter(|n| *n > 0 && *n <= page_count) {
                                            let end = (start + 15).min(page_count);
                                            let mut result = json!({"found":false,"dirty":false,"revision":revision,
                                                "startPage":start,"scannedPages":end-start+1,"pageCount":page_count,
                                                "nextPdfCursor":(end<page_count).then(||format!("{revision}:{}",end+1))});
                                            let hit_page = match query {
                                                "pdf second page needle" => Some(2),
                                                "pdf late needle" => Some(145),
                                                _ => None,
                                            };
                                            if let Some(page) = hit_page.filter(|page| (start..=end).contains(page)) {
                                                result["found"] = json!(true);
                                                result["scannedPages"] = json!(page-start+1);
                                                result["pageNumber"] = json!(page);
                                                result["snippet"] = json!(query);
                                                result["line"] = json!(1);
                                                result["column"] = json!(1);
                                                result["nextPdfCursor"] = serde_json::Value::Null;
                                            }
                                            reply["editorResult"] = result;
                                        } else {
                                            reply = json!({"status":"failed","applied":false,"windowId":window,"errorCode":"ui_not_ready"});
                                        }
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
                                    let original_id = format!("gpui-original:{window}:7");
                                    let conflict_id = format!("gpui-conflict:{window}:7");
                                    let native_history_id = format!("gpui-history:{window}:7");
                                    let (id, text, dirty) = if requested == diff_id
                                        && window == "native-two"
                                    {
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
                                    } else if requested == native_history_id
                                        && window == "native-two"
                                    {
                                        (native_history_id,"[Loaded Git History rows]\nCommit: native123\nSubject: native graph subject needle",false)
                                    } else if requested == conflict_id && window == "native-two" {
                                        (conflict_id, "--- Base ---\nbase\n--- Ours ---\nours\n--- Theirs ---\ntheirs conflict needle", false)
                                    } else if requested == original_id && window == "native-two" {
                                        (original_id, "immutable original revision needle", false)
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
                                json!([global_test_tab("foreign-tab", "other-workspace"),{"id":"markdown-tab","workspaceId":"other-workspace","kind":"markdownViewer","title":"Markdown preview"},{"id":"markdown-unmounted-tab","workspaceId":"other-workspace","kind":"markdownViewer","title":"Unmounted preview"},{"id":"pdf-tab","workspaceId":"other-workspace","kind":"pdf","title":"PDF preview"},{"id":"pdf-unmounted-tab","workspaceId":"other-workspace","kind":"pdf","title":"Headless PDF"},{"id":"history-tab","workspaceId":"other-workspace","kind":"gitHistory","title":"Git History"},{"id":"z-git-unmounted-history","workspaceId":"other-workspace","kind":"gitHistory","title":"Queried History"},{"id":"z-git-unmounted-diff","workspaceId":"other-workspace","kind":"gitDiff","title":"Queried Diff"},{"id":"z-editor-unmounted","workspaceId":"other-workspace","kind":"editor","title":"Unmounted Editor"},{"id":"z-editor-draft","workspaceId":"other-workspace","kind":"editor","title":"Scratch"}])
                            }
                            _ => panic!("archived workspace must not be queried"),
                        },
                        "tab.find" => {
                            let id = payload["id"].as_str().unwrap();
                            if id.starts_with("z-editor-") {
                                json!({"id":id,"workspaceId":"other-workspace","kind":"editor","title":"Editor fixture"})
                            } else if id == "markdown-tab" {
                                json!({"id":id,"workspaceId":"other-workspace","kind":"markdownViewer","title":"Markdown preview"})
                            } else if id == "markdown-unmounted-tab" {
                                json!({"id":id,"workspaceId":"other-workspace","kind":"markdownViewer","title":"Unmounted preview"})
                            } else if id == "pdf-tab" {
                                json!({"id":id,"workspaceId":"other-workspace","kind":"pdf","title":"PDF preview"})
                            } else if id == "pdf-unmounted-tab" {
                                json!({"id":id,"workspaceId":"other-workspace","kind":"pdf","title":"Headless PDF"})
                            } else if id == "history-tab" {
                                json!({"id":id,"workspaceId":"other-workspace","kind":"gitHistory","title":"Git History"})
                            } else if id == "z-git-unmounted-history" {
                                json!({"id":id,"workspaceId":"other-workspace","kind":"gitHistory","title":"Queried History"})
                            } else if id == "z-git-unmounted-diff" {
                                json!({"id":id,"workspaceId":"other-workspace","kind":"gitDiff","title":"Queried Diff"})
                            } else {
                                global_test_tab(
                                    id,
                                    if id == "archived-tab" {
                                        "archived-workspace"
                                    } else {
                                        "other-workspace"
                                    },
                                )
                            }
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
        // The global-tabs fixture now exercises many paginated PDF/Git and
        // multi-window editor requests. Each UI receipt intentionally polls
        // at the production cadence; a 30s whole-child budget is too tight
        // on loaded Windows hosts. Keep the short bound for the identity
        // attack scenarios and a separate finite budget for the large case.
        let child_budget = Duration::from_secs(if scenario == "global-tabs" { 90 } else { 30 });
        let started = std::time::Instant::now();
        let output = tokio::time::timeout(child_budget, command.output())
            .await
            .unwrap_or_else(|_| panic!("MCP security scenario {scenario} exceeded {child_budget:?}"))
            .unwrap();
        eprintln!("MCP security scenario {scenario}: {:?}", started.elapsed());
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
        assert_eq!(items.len(), 18);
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
        for (id, needle, coverage, dirty) in [
            ("z-editor-unmounted", "saved editor needle", "unmountedEditorSource", false),
            ("z-editor-draft", "recovered scratch needle", "recoveredUntitledDraft", true),
        ] {
            let content = execute_tool("alera.read_tab", &json!({"tabId":id}), &runtime, &mut host).await.unwrap();
            assert_eq!(content["coverage"], coverage);
            assert_eq!(content["page"]["text"], needle);
            assert_eq!(content["page"]["dirty"], dirty);
            let result = execute_tool("alera.search_tabs", &json!({"source":"editor","query":needle,"workspaceId":"other-workspace","afterTabId":"pdf-unmounted-tab"}), &runtime, &mut host).await.unwrap();
            assert_eq!(result["items"].as_array().unwrap().len(), 1);
            assert_eq!(result["items"][0]["tab"]["tabId"], id);
            assert_eq!(result["items"][0]["coverage"], coverage);
        }
        let dirty = execute_tool("alera.read_tab", &json!({"tabId":"z-editor-dirty-priority"}), &runtime, &mut host).await.unwrap();
        assert_eq!(dirty["page"]["text"], "newer unsaved needle");
        assert_eq!(dirty["windowId"], "classic-two");
        assert!(execute_tool("alera.read_tab", &json!({"tabId":"z-editor-conflict"}), &runtime, &mut host).await.is_err());
        assert!(execute_tool("alera.read_tab", &json!({"tabId":"z-editor-loading"}), &runtime, &mut host).await.is_err());
        let explicit = execute_tool("alera.read_tab", &json!({"tabId":"z-editor-conflict","windowId":"classic-two"}), &runtime, &mut host).await.unwrap();
        assert_eq!(explicit["page"]["text"], "unsaved two");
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
        let original_id = "gpui-original:native-two:7";
        assert!(items.iter().any(|tab| tab["tabId"] == original_id
            && tab["diffKind"] == "gitOriginal"
            && tab["coverage"] == "loadedOriginalSnapshot"));
        let original = execute_tool(
            "alera.read_tab",
            &json!({"tabId":original_id}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(original["coverage"], "loadedOriginalSnapshot");
        assert_eq!(
            original["page"]["text"],
            "immutable original revision needle"
        );
        assert_eq!(original["page"]["dirty"], false);
        let hits = execute_tool("alera.search_tabs",&json!({"query":"original revision needle","source":"gitDiff","workspaceId":"other-workspace"}),&runtime,&mut host).await.unwrap();
        assert_eq!(hits["items"].as_array().unwrap().len(), 1);
        assert_eq!(hits["items"][0]["tab"]["tabId"], original_id);
        assert_eq!(hits["items"][0]["coverage"], "loadedOriginalSnapshot");
        let focus=execute_tool("alera.select_tab",&json!({"tabId":original_id,"workspaceId":"other-workspace","projectId":"other-project"}),&runtime,&mut host).await.unwrap();
        assert_eq!(focus["tabId"], original_id);
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"gpui-original:native-two:8"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":original_id,"windowId":"native-one"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        let conflict_id = "gpui-conflict:native-two:7";
        assert!(items.iter().any(|tab| tab["tabId"] == conflict_id
            && tab["diffKind"] == "gitConflictCompare"
            && tab["coverage"] == "loadedConflictSnapshot"));
        let conflict = execute_tool(
            "alera.read_tab",
            &json!({"tabId":conflict_id}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(conflict["coverage"], "loadedConflictSnapshot");
        assert!(conflict["page"]["text"]
            .as_str()
            .unwrap()
            .contains("--- Ours ---"));
        assert_eq!(conflict["page"]["dirty"], false);
        let hits=execute_tool("alera.search_tabs",&json!({"query":"theirs conflict needle","source":"gitDiff","workspaceId":"other-workspace"}),&runtime,&mut host).await.unwrap();
        assert_eq!(hits["items"].as_array().unwrap().len(), 1);
        assert_eq!(hits["items"][0]["tab"]["tabId"], conflict_id);
        assert_eq!(hits["items"][0]["coverage"], "loadedConflictSnapshot");
        let focus=execute_tool("alera.select_tab",&json!({"tabId":conflict_id,"workspaceId":"other-workspace","projectId":"other-project"}),&runtime,&mut host).await.unwrap();
        assert_eq!(focus["tabId"], conflict_id);
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"gpui-conflict:native-two:8"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":conflict_id,"windowId":"native-one"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        let markdown = execute_tool(
            "alera.read_tab",
            &json!({"tabId":"markdown-tab"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(markdown["source"], "markdown");
        assert_eq!(markdown["coverage"], "loadedMarkdownSource");
        assert_eq!(
            markdown["page"]["text"],
            "# Preview\n😀 loaded markdown needle"
        );
        assert_eq!(markdown["page"]["dirty"], true);
        let hit=execute_tool("alera.search_tabs",&json!({"source":"markdown","query":"loaded markdown needle","workspaceId":"other-workspace"}),&runtime,&mut host).await.unwrap();
        assert_eq!(hit["items"].as_array().unwrap().len(), 1);
        assert_eq!(hit["items"][0]["tab"]["tabId"], "markdown-tab");
        assert_eq!(hit["items"][0]["coverage"], "loadedMarkdownSource");
        assert_eq!(hit["items"][0]["line"], 2);
        assert_eq!(hit["items"][0]["column"], 3);
        assert_eq!(hit["items"][0]["dirty"], true);
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"markdown-tab","source":"editor"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"markdown-tab","windowId":"native-two"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        let focus=execute_tool("alera.select_tab",&json!({"tabId":"markdown-tab","windowId":"classic-one","workspaceId":"other-workspace","projectId":"other-project"}),&runtime,&mut host).await.unwrap();
        assert_eq!(focus["tabId"], "markdown-tab");
        let unmounted = execute_tool("alera.read_tab", &json!({"tabId":"markdown-unmounted-tab"}), &runtime, &mut host).await.unwrap();
        assert_eq!(unmounted["coverage"], "unmountedMarkdownFile");
        assert_eq!(unmounted["page"]["text"], "# Unmounted\nregistered file needle");
        assert_eq!(unmounted["page"]["dirty"], false);
        let unmounted_hits = execute_tool("alera.search_tabs", &json!({"source":"markdown","query":"registered file needle","workspaceId":"other-workspace"}), &runtime, &mut host).await.unwrap();
        assert_eq!(unmounted_hits["items"].as_array().unwrap().len(), 1);
        assert_eq!(unmounted_hits["items"][0]["tab"]["tabId"], "markdown-unmounted-tab");
        assert_eq!(unmounted_hits["items"][0]["coverage"], "unmountedMarkdownFile");
        let pdf = execute_tool(
            "alera.read_tab",
            &json!({"tabId":"pdf-tab"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(pdf["source"], "pdf");
        assert_eq!(pdf["coverage"], "boundedOpenedPdfText");
        assert_eq!(pdf["page"]["dirty"], false);
        assert!(pdf["page"]["text"]
            .as_str()
            .unwrap()
            .contains("--- PDF page 2 ---"));
        let hits=execute_tool("alera.search_tabs",&json!({"source":"pdf","query":"pdf second page needle","workspaceId":"other-workspace"}),&runtime,&mut host).await.unwrap();
        assert_eq!(hits["items"].as_array().unwrap().len(), 1);
        assert_eq!(hits["items"][0]["tab"]["tabId"], "pdf-tab");
        assert_eq!(hits["items"][0]["coverage"], "openedPdfPageText");
        assert_eq!(hits["items"][0]["pageNumber"], 2);
        assert_eq!(hits["items"][0]["dirty"], false);
        for (query, expected_hit) in [("pdf late needle", true), ("pdf absent long", false)] {
            let mut args = json!({"source":"pdf","query":query,"workspaceId":"other-workspace"});
            let mut pages = 0u64;
            let mut matched = false;
            for batch in 0..12 {
                let result = execute_tool("alera.search_tabs", &args, &runtime, &mut host).await.unwrap();
                pages += result["scannedPdfPages"].as_u64().unwrap();
                if let Some(hit) = result["items"].as_array().unwrap().first() {
                    assert_eq!(hit["pageNumber"], 145);
                    matched = true;
                }
                if result["nextPdfCursor"].is_null() { assert_eq!(result["truncated"], false); break; }
                assert!(batch < 11);
                assert_eq!(result["truncated"], true);
                assert_eq!(result["nextSource"], "pdf");
                assert_eq!(result["nextAfterTabId"], "pdf-tab");
                args["afterTabId"] = result["nextAfterTabId"].clone();
                args["resumeSource"] = result["nextSource"].clone();
                args["pdfCursor"] = result["nextPdfCursor"].clone();
            }
            assert_eq!(pages, 147);
            assert_eq!(matched, expected_hit);
        }
        assert!(execute_tool("alera.search_tabs", &json!({"source":"pdf","query":"pdf late needle",
            "workspaceId":"other-workspace","afterTabId":"pdf-tab","resumeSource":"pdf",
            "pdfCursor":"ffffffffffffffffffffffffffffffff:17"}), &runtime, &mut host).await.is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"pdf-tab","source":"markdown"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"pdf-tab","windowId":"native-two"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        let focus=execute_tool("alera.select_tab",&json!({"tabId":"pdf-tab","windowId":"classic-one","workspaceId":"other-workspace","projectId":"other-project"}),&runtime,&mut host).await.unwrap();
        assert_eq!(focus["tabId"], "pdf-tab");
        let unmounted_pdf = execute_tool("alera.read_tab", &json!({"tabId":"pdf-unmounted-tab"}), &runtime, &mut host).await.unwrap();
        assert_eq!(unmounted_pdf["coverage"], "boundedUnmountedPdfText");
        assert!(unmounted_pdf["page"]["text"].as_str().unwrap().contains("headless source"));
        let mut args = json!({"source":"pdf","query":"headless late needle","workspaceId":"other-workspace"});
        let mut pages = 0u64;
        let mut matched = false;
        for batch in 0..12 {
            let result = execute_tool("alera.search_tabs", &args, &runtime, &mut host).await.unwrap();
            pages += result["scannedPdfPages"].as_u64().unwrap();
            if let Some(hit) = result["items"].as_array().unwrap().first() {
                assert_eq!(hit["tab"]["tabId"], "pdf-unmounted-tab");
                assert_eq!(hit["pageNumber"], 145);
                assert_eq!(hit["coverage"], "unmountedPdfPageText");
                matched = true;
            }
            if result["nextPdfCursor"].is_null() { assert_eq!(result["truncated"], false); break; }
            assert!(batch < 11);
            assert_eq!(result["nextAfterTabId"], "pdf-unmounted-tab");
            args["afterTabId"] = result["nextAfterTabId"].clone();
            args["resumeSource"] = result["nextSource"].clone();
            args["pdfCursor"] = result["nextPdfCursor"].clone();
        }
        assert_eq!(pages, 147);
        assert!(matched);
        let history = execute_tool(
            "alera.read_tab",
            &json!({"tabId":"history-tab"}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(history["source"], "gitHistory");
        assert_eq!(history["coverage"], "loadedGitHistoryRows");
        assert_eq!(history["page"]["dirty"], false);
        assert!(history["page"]["text"]
            .as_str()
            .unwrap()
            .contains("Commit: abc123"));
        let hits=execute_tool("alera.search_tabs",&json!({"source":"gitHistory","query":"loaded graph needle","workspaceId":"other-workspace"}),&runtime,&mut host).await.unwrap();
        assert_eq!(hits["items"].as_array().unwrap().len(), 1);
        assert_eq!(hits["items"][0]["tab"]["tabId"], "history-tab");
        assert_eq!(hits["items"][0]["coverage"], "loadedGitHistoryRows");
        assert_eq!(hits["gitHistoryCoverage"], "loadedFilteredOrBoundedQueriedRows");
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"history-tab","source":"gitDiff"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"history-tab","windowId":"native-two"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        let focus=execute_tool("alera.select_tab",&json!({"tabId":"history-tab","windowId":"classic-one","workspaceId":"other-workspace","projectId":"other-project"}),&runtime,&mut host).await.unwrap();
        assert_eq!(focus["tabId"], "history-tab");
        for (id, source, coverage, needle) in [
            ("z-git-unmounted-history", "gitHistory", "queriedGitHistoryRows", "queried history needle"),
            ("z-git-unmounted-diff", "gitDiff", "queriedGitDiffSnapshot", "queried diff needle"),
        ] {
            let content = execute_tool("alera.read_tab", &json!({"tabId":id}), &runtime, &mut host).await.unwrap();
            assert_eq!(content["coverage"], coverage);
            assert_eq!(content["page"]["dirty"], false);
            assert!(content["page"]["text"].as_str().unwrap().contains(needle));
            let result = execute_tool("alera.search_tabs", &json!({"source":source,"query":needle,"workspaceId":"other-workspace","afterTabId":"pdf-unmounted-tab"}), &runtime, &mut host).await.unwrap();
            assert_eq!(result["items"].as_array().unwrap().len(), 1);
            assert_eq!(result["items"][0]["tab"]["tabId"], id);
            assert_eq!(result["items"][0]["coverage"], coverage);
        }
        let first = execute_tool("alera.search_tabs", &json!({"source":"gitHistory","query":"late queried commit","workspaceId":"other-workspace","afterTabId":"pdf-unmounted-tab"}), &runtime, &mut host).await.unwrap();
        assert_eq!(first["nextSource"], "gitHistory");
        assert_eq!(first["nextAfterTabId"], "z-git-unmounted-history");
        assert_eq!(first["scannedGitCommits"], 32);
        assert_eq!(first["truncated"], true);
        let second = execute_tool("alera.search_tabs", &json!({"source":"gitHistory","query":"late queried commit","workspaceId":"other-workspace","afterTabId":first["nextAfterTabId"],"resumeSource":first["nextSource"],"gitCursor":first["nextGitCursor"]}), &runtime, &mut host).await.unwrap();
        assert_eq!(second["items"][0]["commitNumber"], 41);
        assert_eq!(second["scannedGitCommits"], 9);
        for query in ["late diff needle", "absent diff needle"] {
            let first = execute_tool("alera.search_tabs", &json!({"source":"gitDiff","query":query,"workspaceId":"other-workspace","afterTabId":"pdf-unmounted-tab"}), &runtime, &mut host).await.unwrap();
            assert_eq!(first["nextSource"], "gitDiff");
            assert_eq!(first["nextAfterTabId"], "z-git-unmounted-diff");
            assert_eq!(first["scannedGitDiffFiles"], 8);
            assert_eq!(first["incompleteGitDiffFiles"], 1);
            assert_eq!(first["truncated"], true);
            let second = execute_tool("alera.search_tabs", &json!({"source":"gitDiff","query":query,"workspaceId":"other-workspace","afterTabId":first["nextAfterTabId"],"resumeSource":first["nextSource"],"gitDiffCursor":first["nextGitDiffCursor"]}), &runtime, &mut host).await.unwrap();
            assert_eq!(second["incompleteGitDiffFiles"], 1);
            assert_eq!(second["incompleteGitDiffTabs"], 1);
            assert_eq!(second["nextGitDiffCursor"], Value::Null);
            if query == "late diff needle" {
                assert_eq!(second["items"][0]["filePath"], "nested/late.txt");
                assert_eq!(second["items"][0]["fileNumber"], 11);
                assert_eq!(second["items"][0]["incompleteFiles"], 1);
                assert_eq!(second["scannedGitDiffFiles"], 3);
            } else {
                assert!(second["items"].as_array().unwrap().is_empty());
                assert_eq!(second["scannedGitDiffFiles"], 4);
            }
        }
        let native_history_id = "gpui-history:native-two:7";
        assert!(items.iter().any(|tab| tab["tabId"] == native_history_id
            && tab["kind"] == "gitHistory"
            && tab["coverage"] == "loadedGitHistoryRows"
            && tab.get("diffKind").is_none()));
        let graph = execute_tool(
            "alera.read_tab",
            &json!({"tabId":native_history_id}),
            &runtime,
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(graph["source"], "gitHistory");
        assert_eq!(graph["coverage"], "loadedGitHistoryRows");
        assert!(graph["page"]["text"]
            .as_str()
            .unwrap()
            .contains("Commit: native123"));
        let hits=execute_tool("alera.search_tabs",&json!({"source":"gitHistory","query":"native graph subject needle","workspaceId":"other-workspace"}),&runtime,&mut host).await.unwrap();
        assert_eq!(hits["items"].as_array().unwrap().len(), 1);
        assert_eq!(hits["items"][0]["tab"]["tabId"], native_history_id);
        assert_eq!(hits["items"][0]["coverage"], "loadedGitHistoryRows");
        let focus=execute_tool("alera.select_tab",&json!({"tabId":native_history_id,"workspaceId":"other-workspace","projectId":"other-project"}),&runtime,&mut host).await.unwrap();
        assert_eq!(focus["tabId"], native_history_id);
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":"gpui-history:native-two:8"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":native_history_id,"source":"gitDiff"}),
            &runtime,
            &mut host
        )
        .await
        .is_err());
        assert!(execute_tool(
            "alera.read_tab",
            &json!({"tabId":native_history_id,"windowId":"native-one"}),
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
        assert_eq!(filtered["items"].as_array().unwrap().len(), 16);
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
