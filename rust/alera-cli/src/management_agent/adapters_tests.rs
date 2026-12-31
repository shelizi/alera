use super::*;

#[test]
fn management_adapter_discovery_distinguishes_cli_from_adapter() {
    let dir = tempfile::tempdir().unwrap();
    let cli = dir
        .path()
        .join(if cfg!(windows) { "codex.cmd" } else { "codex" });
    let adapter = dir.path().join(if cfg!(windows) {
        "codex-acp.cmd"
    } else {
        "codex-acp"
    });
    std::fs::write(&cli, b"not executed").unwrap();
    let path = std::env::join_paths([dir.path()]).unwrap();
    assert_eq!(find_installed_program("codex", &path), Some(cli));
    assert!(find_installed_program("codex-acp", &path).is_none());
    let package = Some("@agentclientprotocol/codex-acp");
    assert_eq!(
        discovery_details(false, false, Some(true), package)["status"],
        "cliOnly"
    );
    assert_eq!(
        discovery_details(true, false, Some(true), package)["status"],
        "configuredPathUnavailable"
    );
    assert_eq!(
        discovery_details(false, false, Some(false), package)["status"],
        "adapterMissing"
    );
    std::fs::write(&adapter, b"not executed").unwrap();
    assert_eq!(find_installed_program("codex-acp", &path), Some(adapter));
    assert_eq!(
        discovery_details(false, true, Some(true), package)["status"],
        "available"
    );
    assert!(discovery_details(false, false, None, None)["adapterPackage"].is_null());
}

#[tokio::test]
async fn management_adapter_probe_invalidates_changed_file_and_finishes_before_callback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("adapter");
    std::fs::write(&path, b"first").unwrap();
    let stamp = AdapterFileStamp::read(&path).unwrap();
    let result: AdapterProbeResult = Arc::new(Mutex::new((
        Some(stamp.clone()),
        json!({"status":"initialized","handshakeVerified":true}),
    )));
    let mut manager = ManagementAgent::default();
    manager.probes.insert(
        ManagementProvider::Codex,
        AdapterProbe {
            revision: 1,
            configured: Some(path.clone()),
            result: result.clone(),
            task: tokio::spawn(std::future::pending()),
        },
    );
    assert!(!manager.is_active()); // join handle has not returned
    assert_eq!(
        manager.probe_status(ManagementProvider::Codex, 1, Some(&path), Some(&stamp))
            ["handshakeVerified"],
        true
    );
    std::fs::write(&path, b"updated launch file").unwrap();
    let changed = AdapterFileStamp::read(&path).unwrap();
    assert_ne!(stamp, changed);
    assert_eq!(
        manager.probe_status(ManagementProvider::Codex, 1, Some(&path), Some(&changed))
            ["status"],
        "notTested"
    );
    let observed = result.clone();
    result.lock().unwrap().1 = json!({"status":"checking"});
    assert!(manager.is_active());
    drop(ProbeFinishGuard {
        result,
        notify: Some(Box::new(move || {
            assert_eq!(observed.lock().unwrap().1["status"], "interrupted");
        })),
    });
    assert!(!manager.is_active());
}

#[tokio::test]
async fn management_adapter_probe_is_revision_scoped_and_does_not_create_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut manager = ManagementAgent::default();
    let missing = dir.path().join(if cfg!(windows) {
        "codex-acp.exe"
    } else {
        "codex-acp"
    });
    let started = manager
        .start_adapter_probe(
            ManagementProvider::Codex,
            7,
            Some(missing.clone()),
            dir.path().join("probe"),
            || {},
        )
        .unwrap();
    assert_eq!(started["status"], "checking");
    assert_eq!(
        manager.probe_status(ManagementProvider::Codex, 8, Some(&missing), None)["status"],
        "notTested"
    );
    let probe = manager.probes.get_mut(&ManagementProvider::Codex).unwrap();
    tokio::time::timeout(Duration::from_secs(5), &mut probe.task)
        .await
        .unwrap()
        .unwrap();
    let result = manager.probe_status(ManagementProvider::Codex, 7, Some(&missing), None);
    assert_eq!(result["status"], "adapterUnavailable");
    assert_eq!(result["handshakeVerified"], false);
    assert_eq!(result["sessionVerified"], false);
    assert_eq!(manager.active_count(), 0);
    assert!(!manager.is_active());
    assert!(manager.named.is_empty());
}

// Opt-in real-host diagnostic, never part of unattended regression tests.
#[tokio::test]
#[ignore = "launches locally installed ACP adapters for initialize-only diagnostics"]
async fn management_installed_adapter_initialize_probe() {
    let dir = tempfile::tempdir().unwrap();
    for provider in ManagementProvider::ALL {
        let result = match crate::management_native::resolve_launch(provider, None, None) {
            Some(launch) => {
                crate::management_acp_transport::probe_initialized_adapter(
                    provider,
                    &launch,
                    dir.path(),
                )
                .await
            }
            None => {
                json!({"status":"adapterUnavailable","handshakeVerified":false,"sessionVerified":false,"promptVerified":false})
            }
        };
        assert_eq!(result["sessionVerified"], false);
        assert_eq!(result["promptVerified"], false);
        println!(
            "MANAGEMENT_ACP_PROBE {}",
            json!({"provider":provider,"result":result})
        );
    }
}

/// Opt-in provider acceptance. Creates one separate native conversation
/// per installed provider, never touches existing user conversations,
/// registers MCP, answers authentication, or sends a prompt.
#[tokio::test]
#[ignore = "creates isolated native ACP test conversations and reloads their exact IDs"]
async fn management_installed_adapter_session_roundtrip() {
    let root = tempfile::tempdir().unwrap();
    for (index, provider) in ManagementProvider::ALL.into_iter().enumerate() {
        let cwd = root.path().join(format!("provider-{index}"));
        std::fs::create_dir(&cwd).unwrap();
        let mut result = json!({"handshakeVerified":false,"sessionVerified":false,
            "resumeVerified":false,"promptVerified":false,"cleanupConfirmed":false});
        if let Ok(path) = resolve_preset(provider, None, &std::env::var_os("PATH").unwrap()) {
            let checked: Result<(), AcpError> = async {
                result["stage"] = json!("initialize");
                let mut process =
                    AcpProcess::spawn(provider, &path, &cwd, env!("CARGO_PKG_VERSION")).await?;
                result["handshakeVerified"] = json!(true);
                result["loadSession"] = json!(process.session.capabilities.load_session);
                result["stage"] = json!("sessionNew");
                let opened = process.session.open(&cwd, &[], None).await;
                let native = if opened.is_ok() {
                    process.session.session_id().map(str::to_owned)
                } else {
                    None
                };
                let closed = process.shutdown_gracefully(ACP_SHUTDOWN_GRACE).await;
                result["cleanupConfirmed"] = json!(closed.is_ok());
                result["firstShutdownOutcome"] =
                    json!(closed.map_or("unconfirmed", |outcome| outcome.wire()));
                opened?;
                let native = native.ok_or(AcpError::UnexpectedResponse)?;
                result["sessionVerified"] = json!(true);
                if result["cleanupConfirmed"] != true {
                    return Err(AcpError::Failed);
                }
                if result["loadSession"] != true {
                    result["stage"] = json!("loadNotAdvertised");
                    return Ok(());
                }
                result["stage"] = json!("resumeInitialize");
                let mut resumed =
                    AcpProcess::spawn(provider, &path, &cwd, env!("CARGO_PKG_VERSION")).await?;
                result["stage"] = json!("sessionLoad");
                let loaded = resumed.session.open(&cwd, &[], Some(&native)).await;
                let same = resumed.session.session_id() == Some(native.as_str());
                let closed = resumed.shutdown_gracefully(ACP_SHUTDOWN_GRACE).await;
                result["cleanupConfirmed"] = json!(closed.is_ok());
                result["secondShutdownOutcome"] =
                    json!(closed.map_or("unconfirmed", |outcome| outcome.wire()));
                let replay = loaded?;
                if !same {
                    return Err(AcpError::UnexpectedResponse);
                }
                result["resumeVerified"] = json!(true);
                result["replayUpdates"] = json!(replay.len());
                result["stage"] = json!("finished");
                Ok(())
            }
            .await;
            if let Err(error) = checked {
                result["error"] = json!(match error {
                    AcpError::Remote(code) => format!("remote error {code}"),
                    AcpError::Io(_) => "launch or I/O failure".into(),
                    other => other.to_string(),
                });
            }
        } else {
            result["stage"] = json!("adapterUnavailable");
        }
        assert!(result["resumeVerified"] != true || result["sessionVerified"] == true);
        println!(
            "MANAGEMENT_ACP_SESSION {}",
            json!({"provider":provider,"result":result})
        );
    }
}

#[test]
fn preset_paths_reject_arbitrary_commands() {
    let root = std::env::current_dir().unwrap();
    assert!(valid_preset_path(
        ManagementProvider::Claude,
        &root.join("claude-agent-acp")
    ));
    assert!(!valid_preset_path(
        ManagementProvider::Claude,
        &root.join("codex-acp")
    ));
    assert!(!valid_preset_path(
        ManagementProvider::Claude,
        Path::new("claude-agent-acp")
    ));
}
