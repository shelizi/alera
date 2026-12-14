//! Real isolated Host, management ACP bridge and Windows ConPTY input acceptance.
use super::*;
use alera_core::{
    management_acp::ManagementProvider,
    runtime::{Project, ProjectKind, RuntimeStore, Workspace, WorkspaceKind, WorkspaceStatus},
};
use std::fs;

fn app_client(port: u16, token: &str) -> Client {
    let (mut writer, mut reader) = connect(port);
    send(
        &mut writer,
        json!({"id":0,"type":"hello","payload":{
            "protocolVersion":PROTOCOL_VERSION,"token":token,"clientKind":"app"
        }}),
    );
    assert_eq!(read_response(&mut reader, 0)["ok"], true);
    Client {
        writer,
        reader,
        id: 0,
    }
}

#[test]
#[ignore = "requires isolated Windows Host feature and installed Node.js; no live provider or account"]
fn management_input_real_host_pty() {
    run_management_input_real_host(None);
}

#[test]
#[ignore = "requires installed Pi CLI JS entry via ALERA_TEST_PI_ENTRY; local fake model only"]
fn management_input_real_host_pi() {
    let entry = std::path::PathBuf::from(
        std::env::var_os("ALERA_TEST_PI_ENTRY")
            .expect("ALERA_TEST_PI_ENTRY must point to installed Pi cli.js"),
    );
    assert!(entry.is_absolute() && entry.is_file());
    run_management_input_real_host(Some(entry));
}

fn run_management_input_real_host(pi_entry: Option<std::path::PathBuf>) {
    let sandbox = tempfile::tempdir().unwrap();
    let root = sandbox.path();
    let workspace = root.join("workspace");
    fs::create_dir_all(&workspace).unwrap();
    fs::write(
        root.join("management-input-fixture.marker"),
        "isolated-host-conformance",
    )
    .unwrap();
    let node = std::env::split_paths(&std::env::var_os("PATH").expect("Node.js PATH"))
        .map(|p| p.join("node.exe"))
        .find(|p| p.is_file())
        .expect("Node.js");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/terminal_host_conformance/management_input_acp_fixture.cjs");
    let adapter = root.join("claude-agent-acp.cmd");
    let pi_arg = pi_entry
        .as_ref()
        .map(|entry| format!(" \"{}\"", entry.display()))
        .unwrap_or_default();
    fs::write(
        &adapter,
        format!(
            "@echo off\r\n\"{}\" \"{}\" --acp \"{}\"{}\r\n",
            node.display(),
            fixture.display(),
            workspace.display(),
            pi_arg
        ),
    )
    .unwrap();
    let session_id = uuid::Uuid::new_v4().to_string();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let store = RuntimeStore::open(root).await.unwrap();
            if pi_entry.is_some() {
                let mut settings = alera_core::runtime::RuntimeAgentStatusHookSettings::default();
                settings.set_enabled("pi", true);
                store.set_agent_status_hook_settings(&settings).await.unwrap();
            }
            let now = chrono::Utc::now();
            let path = workspace.to_string_lossy().into_owned();
            store
                .upsert_project(Project {
                    id: "input-project".into(),
                    name: "Input fixture".into(),
                    repo_path: path.clone(),
                    created_at: now,
                    updated_at: now,
                    kind: ProjectKind::GitRepository,
                })
                .await
                .unwrap();
            store
                .upsert_workspace(Workspace {
                    id: "input-workspace".into(),
                    instance_id: uuid::Uuid::new_v4().to_string(),
                    host_id: "local".into(),
                    project_id: "input-project".into(),
                    name: "Input workspace".into(),
                    branch: None,
                    path,
                    created_at: now,
                    updated_at: now,
                    kind: WorkspaceKind::Main,
                    status: WorkspaceStatus::Active,
                    source_branch: None,
                    reuses_existing_branch: false,
                    is_pinned: false,
                    tag_ids: vec![],
                    tag_names: vec![],
                    section_id: None,
                    parent_workspace_id: None,
                    child_count: 0,
                    archived_at: None,
                })
                .await
                .unwrap();
            let mut prefs = store.management_preferences().await.unwrap();
            prefs.preferences.default_provider = Some(ManagementProvider::Claude);
            prefs.preferences.mcp_auto_approve = true;
            prefs.preferences.adapter_paths.insert(
                ManagementProvider::Claude,
                adapter.to_string_lossy().into_owned(),
            );
            store
                .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
                .await
                .unwrap();
        });
    let token = uuid::Uuid::new_v4().simple().to_string();
    let (_host, port) = isolated_host(root, &token, false);
    assert!(records(root)
        .iter()
        .any(|r| r["msg"] == "isolated host skipped global integration writes"));
    let mut app = app_client(port, &token);
    app.call(
        "managementAgent.createSession",
        json!({"managementSessionId":session_id,
        "provider":"claude","title":"Isolated input fixture","mcpEnabled":true}),
    );
    let started = app.call(
        "managementAgent.startSession",
        json!({"managementSessionId":session_id}),
    );
    let generation = started["generation"]
        .as_str()
        .expect("management generation")
        .to_owned();
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let status = app.call(
            "managementAgent.sessionStatus",
            json!({"managementSessionId":session_id}),
        );
        if status["live"]["phase"] == "ready" {
            break;
        }
        assert!(
            !matches!(status["live"]["phase"].as_str(), Some("failed" | "stopped")),
            "Fixture ACP startup failed"
        );
        assert!(
            Instant::now() < deadline,
            "Fixture ACP did not become ready"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    app.call(
        "managementAgent.prompt",
        json!({"managementSessionId":session_id,
        "generation":generation,"text":"Run the isolated management input fixture."}),
    );
    let deadline = Instant::now() + Duration::from_secs(100);
    let proof = loop {
        let status = app.call(
            "managementAgent.sessionStatus",
            json!({"managementSessionId":session_id}),
        );
        if let Ok(error) = fs::read_to_string(root.join("management-input-error.txt")) {
            panic!("Isolated ACP fixture: {error}");
        }
        if status["live"]["phase"] == "ready" {
            if let Ok(raw) = fs::read_to_string(root.join("management-input-proof.json")) {
                break serde_json::from_str::<Value>(&raw).unwrap();
            }
        }
        assert!(
            !matches!(status["live"]["phase"].as_str(), Some("failed" | "stopped")),
            "Management fixture stopped"
        );
        assert!(
            Instant::now() < deadline,
            "Real input fixture did not finish"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    for key in ["typeEnter", "customPrompt", "interrupt", "recovered"] {
        assert_eq!(proof[key], true);
    }
    assert_eq!(proof["piRequests"], if pi_entry.is_some() { 1 } else { 0 });
    // Drop only the app connection and reopen against the same real Host.
    drop(app);
    let mut reopened = app_client(port, &token);
    let status = reopened.call(
        "managementAgent.sessionStatus",
        json!({"managementSessionId":session_id}),
    );
    assert_eq!(status["live"]["generation"], generation);
    assert_eq!(status["live"]["phase"], "ready");
    let receipts = status["recentActionReceipts"].as_array().unwrap();
    assert!(receipts
        .iter()
        .any(|r| r["actionKind"] == "openTerminal" && r["status"] == "applied"));
    assert!(
        receipts
            .iter()
            .filter(|r| r["actionKind"] == "terminalInput" && r["status"] == "delivered")
            .count()
            >= 6
    );
    let terminal = reopened.call(
        "terminal.read",
        json!({"sessionId":proof["handle"],"maxBytes":8192}),
    );
    assert_eq!(terminal["running"], true);
    if pi_entry.is_none() {
        assert!(terminal["text"]
            .as_str()
            .unwrap()
            .contains("ALERA_FIXTURE_INTERRUPTED"));
    } else {
        assert!(receipts.iter().any(|r| r["actionKind"] == "agentMessage" && r["status"] == "delivered"));
        assert!(workspace.join("pi-input-recovered.txt").is_file());
        println!("REAL_PI_INPUT_PASS: installed Pi TUI, real Alera Hook, verified agentMessage, exact prompt, loopback model response, return to shell");
    }
    reopened.call(
        "managementAgent.stop",
        json!({"managementSessionId":session_id,"generation":generation}),
    );
    reopened.call("host.shutdown", json!({"force":true}));
    println!("REAL_MANAGEMENT_INPUT_PASS: isolated ACP, MCP, ConPTY, custom process, durable receipts and app reconnect");
}
