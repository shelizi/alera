use super::*;
use std::collections::HashSet;

fn prepare(name: &str, args: Value) -> Result<PreparedRead, CatalogError> {
    find_tool(name)
        .ok_or(CatalogError::UnknownTool)?
        .prepare(&args)
}

#[test]
fn catalog_has_seven_unique_read_only_tools_and_closed_schemas() {
    let catalog = catalog_json();
    let tools = catalog["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 7);
    let names: HashSet<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 7);
    for tool in tools {
        assert_eq!(tool["access"], "read");
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        assert_eq!(tool["timeoutSeconds"], 15);
    }
    for name in [
        "shell",
        "write_terminal",
        "alera.update_setting",
        "agentControl.send",
        "terminal.write",
    ] {
        assert!(find_tool(name).is_none());
    }
}

#[test]
fn strict_parameters_reject_unknown_nested_invalid_and_unbounded_values() {
    for args in [
        json!(null),
        json!([]),
        json!({"method":"workspace.upsert"}),
        json!({"limit":0}),
        json!({"limit":101}),
        json!({"offset":100001}),
        json!({"limit":"2"}),
        json!({"limit":1.5}),
        json!({"limit":-1}),
        json!({"limit":true}),
        json!({"projectId":null}),
        json!({"projectId":{"id":"x"}}),
        json!({"projectId":" "}),
        json!({"projectId":" id"}),
        json!({"projectId":"id\nother"}),
        json!({"projectId":"界".repeat(86)}),
    ] {
        assert_eq!(
            prepare("list_workspaces", args).unwrap_err(),
            CatalogError::InvalidArguments
        );
    }
    assert!(prepare("list_tabs", json!({})).is_err());
    assert!(prepare("read_terminal", json!({"handle":"h","maxBytes":8193})).is_err());
    assert!(prepare(
        "read_terminal",
        json!({"handle":"h","cursor":9_007_199_254_740_992_u64})
    )
    .is_err());
}

#[test]
fn prepared_routes_match_existing_host_methods_and_cannot_be_overridden() {
    for (name, args, method, payload) in [
        (
            "list_projects",
            json!({"limit":1}),
            "project.list",
            json!({}),
        ),
        ("list_workspaces", json!({}), "workspace.listAll", json!({})),
        (
            "list_workspaces",
            json!({"projectId":"p"}),
            "workspace.list",
            json!({"projectId":"p"}),
        ),
        (
            "list_tabs",
            json!({"workspaceId":"w"}),
            "tab.list",
            json!({"workspaceId":"w"}),
        ),
        (
            "list_agent_profiles",
            json!({}),
            "agentProfile.list",
            json!({}),
        ),
        (
            "list_terminals",
            json!({"workspaceId":"w"}),
            "orchestration.terminals",
            json!({"workspace":"w"}),
        ),
        (
            "show_terminal",
            json!({"handle":"h"}),
            "orchestration.terminalShow",
            json!({"handle":"h"}),
        ),
        (
            "read_terminal",
            json!({"handle":"h","cursor":12}),
            "terminal.read",
            json!({"sessionId":"h","cursor":12,"maxBytes":8192}),
        ),
    ] {
        let prepared = prepare(name, args).unwrap();
        assert_eq!(prepared.method(), method);
        assert_eq!(prepared.payload(), &payload);
    }
}

#[test]
fn metadata_results_are_sorted_paginated_and_projected_to_safe_fields() {
    let request = prepare("list_agent_profiles", json!({"limit":1,"offset":1})).unwrap();
    let response = request.project_result(json!({"items":[
        {"id":"z","name":"Profile Z","agentType":"codex","command":"secret","managedConfig":{"token":"secret"},"customPrompt":"secret"},
        {"id":"a","name":"Profile A","agentType":"claude","command":"secret"},
        {"id":"m","name":"Profile M","agentType":"codex","command":"secret","managedConfig":{"token":"secret"}}
    ]})).unwrap();
    assert_eq!(
        response["items"],
        json!([{"id":"m","name":"Profile M","agentType":"codex"}])
    );
    assert_eq!(response["totalMatches"], 3);
    assert_eq!(response["nextOffset"], 2);
    assert!(!response.to_string().contains("secret"));
    let request = prepare("list_projects", json!({"limit":1,"offset":1})).unwrap();
    assert_eq!(
        request
            .project_result(json!([{"id":"a","repoPath":"/secret"}]))
            .unwrap()["nextOffset"],
        Value::Null
    );
}

#[test]
fn workspaces_and_tabs_cannot_leak_unrequested_workspace_fields() {
    let result = prepare("list_workspaces", json!({"projectId":"p"}))
        .unwrap()
        .project_result(json!([
            {"id":"one","projectId":"p","status":"active","path":"private"},
            {"id":"two","projectId":"p","status":"archived"},
            {"id":"three","projectId":"other","status":"active"},
            {"id":"four","projectId":"p","status":"active","archivedAt":"date"}
        ]))
        .unwrap();
    assert_eq!(
        result["items"],
        json!([{"id":"one","projectId":"p","status":"active"}])
    );
    let result = prepare("list_tabs", json!({"workspaceId":"one"})).unwrap().project_result(json!([
        {"id":"a","workspaceId":"one","kind":"terminal","payload":{"token":"secret"},"title":"prompt"},
        {"id":"b","workspaceId":"other","kind":"terminal"}
    ])).unwrap();
    assert_eq!(
        result["items"],
        json!([{"id":"a","workspaceId":"one","kind":"terminal"}])
    );
}

#[test]
fn terminal_pages_keep_cursor_and_text_without_duplicate_base64_or_private_payload() {
    let request = prepare("read_terminal", json!({"handle":"h","maxBytes":4})).unwrap();
    let raw = json!({"handle":"h","running":true,"baseCursor":10,"cursor":11,"nextCursor":15,"truncated":false,"text":"test","dataBase64":"dGVzdA==","prompt":"secret"});
    let result = request.project_result(raw.clone()).unwrap();
    assert_eq!(result["text"], "test");
    assert_eq!(result["nextCursor"], 15);
    assert!(result.get("dataBase64").is_none());
    assert!(result.get("prompt").is_none());
    let mut wrong = raw.clone();
    wrong["handle"] = json!("other");
    assert!(request.project_result(wrong).is_err());
    let mut wrong = raw.clone();
    wrong["nextCursor"] = json!(9);
    assert!(request.project_result(wrong).is_err());
    let mut wrong = raw;
    wrong["text"] = json!("x".repeat(13));
    assert!(request.project_result(wrong).is_err());
}

#[test]
fn unexpected_nested_metadata_and_oversized_results_fail_closed() {
    let request = prepare("list_projects", json!({})).unwrap();
    assert!(request
        .project_result(json!([{"id":"one","name":{"token":"secret"}}]))
        .is_err());
    assert!(request
        .project_result(json!([{"id":"one","name":"x".repeat(1025)}]))
        .is_err());
    let request = prepare("list_workspaces", json!({"limit":100})).unwrap();
    let rows = (0..100).map(|i| json!({"id":format!("id-{i}"),"projectId":"p","name":"\"".repeat(1024),"branch":"\"".repeat(1024),"kind":"workspace","status":"active"})).collect::<Vec<_>>();
    assert_eq!(
        request.project_result(json!(rows)).unwrap_err(),
        CatalogError::ResultTooLarge
    );
}
