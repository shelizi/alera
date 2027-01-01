#![cfg(test)]

use super::mobile_gateway_replacement::MobileGatewayReplacement;
use super::server_test_support::account_push_for_test;
use super::*;

use std::net::{Ipv4Addr, Ipv6Addr};

use alera_core::runtime::MobileAccessSettings;
use tokio::net::TcpListener;

#[tokio::test]
async fn mobile_gateway_rebinds_same_port_after_releasing_old_listener() {
    // Another spelling of the same address, so the port is free only once the
    // old listener is gone.
    rebinds_on("localhost", "LOCALHOST").await;
}

#[tokio::test]
#[ignore = "listens for other computers, so Windows asks about the firewall; run it by hand with ALERA_TEST_LISTEN_OUTSIDE=1"]
async fn mobile_gateway_rebinds_same_port_on_every_address() {
    rebinds_on("127.0.0.1", "0.0.0.0").await;
}

#[tokio::test]
async fn a_test_never_listens_for_other_computers() {
    let dir = tempfile::tempdir().unwrap();
    let actor = actor_test_harness::test_actor(&dir, HashMap::new(), HashMap::new()).await;
    for host in ["0.0.0.0", "::", "192.0.2.1"] {
        let settings = MobileAccessSettings {
            enabled: true,
            bind_host: host.to_string(),
            port: 1,
            ..MobileAccessSettings::default()
        };
        let refused = actor.prepare_mobile_gateway_replacement(&settings).await;
        let error = refused.err().expect("refused").to_string();
        assert!(error.contains("only on this computer"), "{host}: {error}");
    }
}

/// Every other place that opens a port names this computer in the same line.
#[test]
fn sources_listen_only_on_this_computer() {
    // What the user configures, and what is no listener of the network.
    const KNOWN: [&str; 3] = [
        "alera-cli/src/terminal_host/server/mobile_gateway_replacement.rs",
        "alera-cli/src/mobile_access/lan_tls.rs",
        "alera-cli/src/agent_status/fx_herdr_receiver.rs",
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut folders: Vec<_> = [
        "alera-cli/src",
        "alera-cli/tests",
        "alera-core/src",
        "alera-core/tests",
        "src",
        "../desktop_gpui/src",
        "../desktop_gpui/tests",
    ]
    .map(|folder| root.join(folder))
    .into();
    let opens = ["Listener::bind(", "Socket::bind("];
    let (mut found, mut outside) = (0, Vec::new());
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let name = path.to_string_lossy().replace('\\', "/");
            if !name.ends_with(".rs") || KNOWN.iter().any(|known| name.ends_with(known)) {
                continue;
            }
            for line in std::fs::read_to_string(&path).unwrap().lines() {
                if !opens.iter().any(|open| line.contains(open)) || line.contains("let opens =") {
                    continue;
                }
                found += 1;
                let here = ["LOCALHOST", "127.0.0.1", "[::1]"];
                if !here.iter().any(|here| line.contains(here)) {
                    outside.push(format!("{name}: {}", line.trim()));
                }
            }
        }
    }
    assert!(found > 20, "the sources were not found");
    assert!(outside.is_empty(), "{outside:#?}");
}

async fn rebinds_on(host: &str, next_host: &str) {
    let port_probe = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = port_probe.local_addr().unwrap().port();
    drop(port_probe);
    let dir = tempfile::tempdir().unwrap();
    let history = TerminalHostHistoryRepository::open(dir.path())
        .await
        .unwrap();
    let runtime_store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let (inbox, _rx) = mpsc::unbounded_channel();
    let current = MobileAccessSettings {
        enabled: true,
        bind_host: host.to_string(),
        port: i64::from(port),
        ..MobileAccessSettings::default()
    };
    let next = MobileAccessSettings {
        enabled: true,
        bind_host: next_host.to_string(),
        port: i64::from(port),
        ..MobileAccessSettings::default()
    };
    let mut actor = ServerActor {
        claude_interrupts: Default::default(),
        runtime_dir: dir.path().to_path_buf(),
        control_file_path: dir.path().join("runtime-host.json"),
        token: "token".to_string(),
        config: TerminalHostConfig::default(),
        history,
        runtime_store: runtime_store.clone(),
        automation_wake: Arc::new(Notify::new()),
        automations_active: false,
        sessions: HashMap::new(),
        ssh_bootstrap_jobs: HashMap::new(),
        project_clone_jobs: HashMap::new(),
        agent_title_jobs: HashMap::new(),
        agent_report_jobs: HashMap::new(),
        agent_report_queue: std::collections::VecDeque::new(),
        agent_report_results: std::collections::VecDeque::new(),
        managed_workspace_jobs: 0,
        mutation_queue: Default::default(),
        agent_quota_cache: None,
        quota_retries: Default::default(),
        agent_quota_fetch_coalescer: Default::default(),
        agent_quota_pace: Default::default(),
        configuration_transfers: Default::default(),
        account_push: account_push_for_test(&dir, &runtime_store).await,
        clients: HashMap::new(),
        mobile_prompt_file_uploads: HashMap::new(),
        mobile_prompt_image_uploads: HashMap::new(),
        agent_presence: AgentPresenceRegistry::default(),
        mcp_ui: Default::default(),
        management_agent: Default::default(),
        access_desk: Default::default(),
        bot_schedules: Default::default(),
        bot_wakes: Default::default(), rooms: Default::default(),
        session_names: Default::default(),
        orchestration_waiters: MessageWaiterRegistry::default(),
        orchestration_delivery_in_flight: HashSet::new(),
        orchestration_delivery_backpressured: HashSet::new(),
        orchestration_output_activity: Default::default(),
        coordinators: HashMap::new(),
        pending_drift_probes: HashSet::new(),
        pending_dispatch_installs: HashMap::new(),
        resources: ResourceMonitorState::default(),
        agent_identity_probe: Default::default(),
        terminal_pulses: Default::default(),
        codex: None,
        codex_starting: None,
        language_approvals: Default::default(),
        deferred_admission: Arc::new(deferred_admission::DeferredAdmission::default()),
        workspace_sidebar_snapshots: Default::default(),
        history_search_state: Default::default(),
        inbox,
        next_client_id: Arc::new(AtomicU64::new(1)),
        mobile_gateway: None,
        shutdown_gen: 0,
        shutdown_timer: Default::default(),
        disposed: false,
    };

    actor
        .apply_mobile_gateway_settings(MobileAccessSettings::default(), current.clone())
        .await
        .unwrap();
    let saved = actor
        .apply_mobile_gateway_settings(current, next)
        .await
        .unwrap();

    assert_eq!(saved.bind_host, next_host);
    assert!(actor.mobile_gateway.is_some());
    actor.dispose().await;
}

#[tokio::test]
async fn mobile_gateway_binds_ipv6_loopback() {
    let port_probe = match TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).await {
        Ok(listener) => listener,
        Err(_) => return,
    };
    let port = port_probe.local_addr().unwrap().port();
    drop(port_probe);
    let dir = tempfile::tempdir().unwrap();
    let actor = actor_test_harness::test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let settings = MobileAccessSettings {
        enabled: true,
        bind_host: "::1".to_string(),
        port: i64::from(port),
        ..MobileAccessSettings::default()
    };

    let replacement = actor
        .prepare_mobile_gateway_replacement(&settings)
        .await
        .unwrap();

    match replacement {
        MobileGatewayReplacement::Bound { bind_address, .. } => {
            assert!(bind_address.starts_with("[::1]:"));
        }
        MobileGatewayReplacement::Disabled => panic!("expected bound mobile gateway"),
        MobileGatewayReplacement::Keep => panic!("expected bound mobile gateway"),
    }
}
