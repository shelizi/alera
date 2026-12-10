use super::*;


#[cfg(windows)]
#[test]
#[ignore = "requires actual installed PowerShell 7 and Windows ConPTY"]
fn desktop_shell_cli_creates_real_powershell7_pty_and_initial_is_idempotent() {
    let pwsh=std::env::var("ALERA_TEST_PWSH").expect("reviewed local pwsh.exe");
    let dir=tempfile::tempdir().unwrap();
    let repo=dir.path().join("project");
    std::fs::create_dir(&repo).unwrap();
    let control=dir.path().join("host.json");
    let token="isolated-desktop-shell";
    let (guard,port)=spawn_host_with_env(dir.path(),&control,token,&[("ALERA_TERMINAL_WORKER_PROCESS","0")]);
    let (mut writer,mut reader)=connect(port);
    handshake(&mut writer,&mut reader,token);
    send(&mut writer,json!({"id":1,"type":"project.register","payload":{"path":repo.to_str().unwrap()}}));
    let registered=read_response(&mut reader,1);
    assert_eq!(registered["ok"],true,"{registered}");
    let workspace=registered["payload"]["mainWorkspace"]["id"].as_str().unwrap().to_owned();
    let create=|shell:&str,initial:bool|{
        let mut command=alera_command_with_isolated_home(dir.path());
        command.args(["terminal","--no-start","--runtime-dir",dir.path().to_str().unwrap(),"--json","create"])
            .arg(format!("--workspace-id={workspace}")).arg(format!("--desktop-shell={shell}"));
        if initial{command.arg("--if-empty");}
        command.output().unwrap()
    };
    let output=create(&pwsh,true);
    assert!(output.status.success(),"CLI create: {}",String::from_utf8_lossy(&output.stderr));
    let created:Value=serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(created["created"],true,"{created}");
    let tab=created["terminal"]["tab"]["id"].as_str().unwrap().to_owned();
    let session=created["terminal"]["tab"]["payload"]["terminalSessionId"].as_str().unwrap().to_owned();
    let again=create(&pwsh,true);
    assert!(again.status.success(),"{}",String::from_utf8_lossy(&again.stderr));
    assert_eq!(serde_json::from_slice::<Value>(&again.stdout).unwrap()["created"],false);
    send(&mut writer,json!({"id":2,"type":"terminal.attach","payload":{"tabId":tab}}));
    let attached=read_response(&mut reader,2);
    assert_eq!(attached["ok"],true,"{attached}");
    const KEY:&str=alera_core::windows_terminal_shell::DESKTOP_WINDOWS_SHELL_KEY;
    assert!(created["terminal"]["tab"]["payload"].get(KEY).is_none(),"Host recovery executable leaked in projected Tab");
    let assert_powershell=|writer:&mut TcpStream,reader:&mut BufReader<TcpStream>,id:i64,label:&str|{
        // The expected marker is not present as a literal in the echoed command.
        let command=format!("Write-Output ('{label}_' + $PSVersionTable.PSVersion.Major)\r");
        send(writer,json!({"id":id,"type":"write","payload":{"sessionId":session,"dataBase64":STANDARD.encode(command.as_bytes())}}));
        let mut bytes=Vec::new();
        loop {
            let message=read_message(reader);
            if message["id"]==id {assert_eq!(message["ok"],true,"{message}");break;}
            collect_output(&message,&mut bytes);
        }
        let expected=format!("{label}_7");
        let deadline=Instant::now()+Duration::from_secs(20);
        while !String::from_utf8_lossy(&bytes).contains(&expected) {
            assert!(Instant::now()<deadline,"actual PowerShell output not observed: {expected}");
            if let Some(message)=read_message_with_timeout(reader,Duration::from_secs(1)){
                collect_output(&message,&mut bytes);
            }
        }
    };
    assert_powershell(&mut writer,&mut reader,3,"ALERA_PS_FIRST");
    // An ordinary projected Tab write preserves private Host data, and
    // a forged replacement is refused before any store/PTY mutation.
    let mut projected=created["terminal"]["tab"].clone();
    projected["title"]=json!("Reviewed Terminal");
    send(&mut writer,json!({"id":4,"type":"tab.upsert","payload":projected}));
    let saved=read_response(&mut reader,4);
    assert_eq!(saved["ok"],true,"{saved}");
    assert!(saved["payload"]["payload"].get(KEY).is_none());
    projected["payload"][KEY]=json!("forged");
    send(&mut writer,json!({"id":5,"type":"tab.upsert","payload":projected}));
    assert_eq!(read_response(&mut reader,5)["ok"],false);
    // Simulate a Classic client requesting cmd on restart. The Host must
    // retain the exact shell originally selected by the desktop route.
    send(&mut writer,json!({"id":6,"type":"terminal.restart","payload":{
        "sessionId":session,"workspaceId":workspace,"tabId":tab,
        "workingDirectory":repo.to_str().unwrap(),"launch":{"shell":"cmd.exe","arguments":["/d"]},"cols":80,"rows":24
    }}));
    let restarted=read_response(&mut reader,6);
    assert_eq!(restarted["ok"],true,"{restarted}");
    assert_powershell(&mut writer,&mut reader,7,"ALERA_PS_RESTART");
    println!("DESKTOP_SHELL_PTY_PASS private metadata survives projected upsert, forged path rejected, real restart remains PowerShell 7");
    // Crash only this isolated test Host (worker disabled). The persisted
    // Tab is retained and the next Host must remint the same shell.
    drop(writer);drop(reader);drop(guard);
    std::fs::remove_file(&control).unwrap();
    let (_guard,port)=spawn_host_with_env(dir.path(),&control,token,&[("ALERA_TERMINAL_WORKER_PROCESS","0")]);
    let (mut writer,mut reader)=connect(port);
    handshake(&mut writer,&mut reader,token);
    send(&mut writer,json!({"id":8,"type":"terminal.attach","payload":{"tabId":tab}}));
    let reopened=read_response(&mut reader,8);
    assert_eq!(reopened["ok"],true,"{reopened}");
    assert_powershell(&mut writer,&mut reader,9,"ALERA_PS_RECOVER");
    send(&mut writer,json!({"id":10,"type":"terminate","payload":{"sessionId":session}}));
    assert_eq!(read_response(&mut reader,10)["ok"],true);
    println!("DESKTOP_SHELL_PTY_PASS CLI -> Host -> real PowerShell 7, initial create idempotent, durable Host restart recovery");
}

#[test]
fn cli_mutations_use_running_runtime_host() {
    let dir = tempfile::tempdir().unwrap();
    let control_path = dir.path().join("host.json");
    let token = "cli-token";
    let (_guard, port) = spawn_host(dir.path(), &control_path, token);

    let (mut writer, mut reader) = connect(port);
    handshake(&mut writer, &mut reader, token);

    let output = alera_core::child_process::windowless_command(env!("CARGO_BIN_EXE_alera"))
        .args([
            "project",
            "--runtime-dir",
            dir.path().to_str().unwrap(),
            "--json",
            "add",
            "--id",
            "cli-project",
            "--name",
            "CLI Project",
            "--repo-path",
            dir.path().to_str().unwrap(),
        ])
        .output()
        .expect("failed to run alera project add");
    assert!(
        output.status.success(),
        "project add failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let project: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(project["id"], json!("cli-project"));

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "never observed projectsChanged");
        let message = read_message(&mut reader);
        if message.get("event").and_then(Value::as_str) == Some("projectsChanged") {
            break;
        }
    }
}

#[test]
fn cli_mutations_use_alternate_runtime_host_control_after_legacy_host_json() {
    let dir = tempfile::tempdir().unwrap();
    let runtime_control_path = dir.path().join("runtime-host.json");
    let token = "alternate-cli-token";
    let (_guard, port) = spawn_host(dir.path(), &runtime_control_path, token);
    std::fs::write(
        dir.path().join("host.json"),
        json!({
            "protocolVersion": 2,
            "port": 1,
            "token": "legacy-token"
        })
        .to_string(),
    )
    .unwrap();

    let (mut writer, mut reader) = connect(port);
    handshake(&mut writer, &mut reader, token);

    let output = alera_core::child_process::windowless_command(env!("CARGO_BIN_EXE_alera"))
        .args([
            "project",
            "--runtime-dir",
            dir.path().to_str().unwrap(),
            "--json",
            "add",
            "--id",
            "alternate-cli-project",
            "--name",
            "Alternate CLI Project",
            "--repo-path",
            dir.path().to_str().unwrap(),
        ])
        .output()
        .expect("failed to run alera project add");
    assert!(
        output.status.success(),
        "project add failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let project: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(project["id"], json!("alternate-cli-project"));

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "never observed projectsChanged");
        let message = read_message(&mut reader);
        if message.get("event").and_then(Value::as_str) == Some("projectsChanged") {
            break;
        }
    }
}

#[test]
fn cli_rejects_unknown_tab_kind() {
    let dir = tempfile::tempdir().unwrap();

    let output = alera_core::child_process::windowless_command(env!("CARGO_BIN_EXE_alera"))
        .args([
            "tab",
            "--runtime-dir",
            dir.path().to_str().unwrap(),
            "--json",
            "create",
            "--workspace-id",
            "workspace-1",
            "--title",
            "Broken",
            "--kind",
            "typo",
        ])
        .output()
        .expect("failed to run alera tab create");

    assert_eq!(
        output.status.code(),
        Some(64),
        "tab create should fail as a usage error: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "invalid tab creation should not print JSON"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Unsupported tab kind"),
        "stderr should explain the invalid tab kind: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !dir.path().join("runtime.sqlite").exists(),
        "invalid tab creation should not open or mutate the runtime store"
    );
}

#[test]
fn cli_bootstrap_cancel_requires_runtime_host_job() {
    let dir = tempfile::tempdir().unwrap();

    let output = alera_core::child_process::windowless_command(env!("CARGO_BIN_EXE_alera"))
        .args([
            "ssh-target",
            "--runtime-dir",
            dir.path().to_str().unwrap(),
            "bootstrap-cancel",
            "--id",
            "target-1",
        ])
        .output()
        .expect("failed to run alera ssh-target bootstrap-cancel");

    assert!(
        !output.status.success(),
        "cancel should fail without a runtime host: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("no active runtime host bootstrap job"),
        "stderr should explain the missing active job: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn text_actions_cli_real_host_crud_and_stale_revision() {
    use std::process::Stdio;
    let dir = tempfile::tempdir().unwrap();
    let control = dir.path().join("host.json");
    let token = "isolated-text-actions-test";
    let (_host, port) = spawn_host(dir.path(), &control, token);
    let (mut writer, mut reader) = connect(port);
    handshake(&mut writer, &mut reader, token);
    send(&mut writer, json!({"id":1,"type":"runtimeSettings.update","payload":{
        "aiTextGeneration":{"enabled":true,"agent":"codex"},
        "textActions":{"actions":[{"id":"seed","name":"Seed","prompt":"Synthetic instruction",
            "agentOverride":"claude","modelOverride":"fixture-model",
            "reasoningByModel":{"fixture-model":"high"}}]}
    }}));
    let seeded = read_response(&mut reader,1);
    assert_eq!(seeded["ok"],true, "isolated settings seeding failed");
    let cli = |operation: &str, revision: Option<i64>, edit: Option<Value>| {
        let mut command = alera_core::child_process::windowless_command(env!("CARGO_BIN_EXE_alera"));
        command.args(["ai-assist","--no-start","--json","--runtime-dir",dir.path().to_str().unwrap(),operation])
            .stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(revision) = revision { command.arg("--expected-revision").arg(revision.to_string()); }
        if let Some(edit) = edit {
            let bytes = serde_json::to_vec(&edit).unwrap();
            let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
            let mut input = child.stdin.take().unwrap();
            input.write_all(&(bytes.len() as u32).to_le_bytes()).unwrap();
            input.write_all(&bytes).unwrap();
            drop(input);
            child.wait_with_output().unwrap()
        } else {
            command.stdin(Stdio::null()).output().unwrap()
        }
    };
    let output = cli("text-actions-settings",None,None);
    assert!(output.status.success(),"Text Actions settings read failed");
    let snapshot: Value = serde_json::from_slice(&output.stdout).unwrap();
    let revision = snapshot["revision"].as_i64().unwrap();
    assert_eq!(snapshot["actions"][0]["id"],"seed");
    assert!(snapshot.get("aiTextGeneration").is_none());
    let output = cli("text-actions-edit",Some(revision),Some(json!({
        "operation":"create","name":"Translate","prompt":"Synthetic 中文 instruction"
    })));
    assert!(output.status.success(),"Text Action create failed");
    let created: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(created["revision"],revision+1);
    let id = created["actions"][1]["id"].as_str().unwrap().to_owned();
    assert_eq!(created["actions"][0],snapshot["actions"][0]);
    let stale = cli("text-actions-edit",Some(revision),Some(json!({"operation":"delete","id":"seed"})));
    assert!(!stale.status.success(),"stale revision must be rejected");
    let output = cli("text-actions-edit",Some(revision+1),Some(json!({
        "operation":"update","id":"seed","name":"Edited","prompt":"Synthetic updated","enabled":false
    })));
    assert!(output.status.success(),"Text Action update failed");
    let updated: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(updated["actions"][0]["agentOverride"],"claude");
    assert_eq!(updated["actions"][0]["modelOverride"],"fixture-model");
    assert_eq!(updated["actions"][0]["reasoningByModel"]["fixture-model"],"high");
    assert_eq!(updated["actions"][0]["enabled"],false);
    let output = cli("text-actions",None,None);
    assert!(output.status.success(),"enabled catalog failed");
    let catalog: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(catalog["actions"].as_array().unwrap().len(),1);
    assert_eq!(catalog["actions"][0]["id"],id);
    assert!(catalog["actions"][0].get("prompt").is_none());
    let output = cli("text-actions-edit",Some(revision+2),Some(json!({"operation":"move","id":id,"direction":-1})));
    assert!(output.status.success(),"Text Action reorder failed");
    let moved: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(moved["actions"][0]["id"],id);
    let output = cli("text-actions-edit",Some(revision+3),Some(json!({"operation":"delete","id":id})));
    assert!(output.status.success(),"Text Action delete failed");
    let deleted: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(deleted["revision"],revision+4);
    assert_eq!(deleted["actions"].as_array().unwrap().len(),1);
    assert_eq!(deleted["actions"][0]["id"],"seed");
}


#[test]
fn native_summary_model_test_real_host_isolated_provider() {
    use std::process::Stdio;
    let dir=tempfile::tempdir().unwrap();
    let control=dir.path().join("host.json");
    let bin=dir.path().join("mock-bin");
    std::fs::create_dir(&bin).unwrap();
    #[cfg(windows)]
    let script=bin.join("pi.cmd");
    #[cfg(not(windows))]
    let script=bin.join("pi");
    #[cfg(windows)]
    let source=concat!(
        "@echo off\r\n",
        "if not \"%~1\"==\"--print\" exit /b 5\r\n",
        "if not \"%~2\"==\"--no-session\" exit /b 5\r\n",
        "if not \"%~3\"==\"--no-tools\" exit /b 5\r\n",
        "if not \"%~4\"==\"--no-extensions\" exit /b 5\r\n",
        "if not \"%~5\"==\"--no-skills\" exit /b 5\r\n",
        "if not \"%~6\"==\"--no-context-files\" exit /b 5\r\n",
        "if not \"%~7\"==\"--mode\" exit /b 5\r\n",
        "if not \"%~8\"==\"text\" exit /b 5\r\n",
        "shift\r\nshift\r\nshift\r\nshift\r\nshift\r\nshift\r\nshift\r\nshift\r\n",
        "if not \"%~1\"==\"--model\" exit /b 5\r\n",
        "if not \"%~2\"==\"fixture/report\" exit /b 5\r\n",
        "if not \"%~3\"==\"--thinking\" exit /b 5\r\n",
        "if not \"%~4\"==\"low\" exit /b 5\r\n",
        "if not \"%~5\"==\"\" exit /b 5\r\n",
        "echo invoked>>\"%ALERA_SUMMARY_FIXTURE_LOG%\"\r\n",
        "if exist \"%ALERA_SUMMARY_FIXTURE_LOG%.fail\" (echo WRONG_MARKER& exit /b 0)\r\n",
        "echo ALERA_MODEL_TEST_OK\r\n"
    );
    #[cfg(not(windows))]
    let source=concat!(
        "#!/bin/sh\n",
        "[ \"$*\" = '--print --no-session --no-tools --no-extensions --no-skills --no-context-files --mode text --model fixture/report --thinking low' ] || exit 5\n",
        "printf 'invoked\\n' >> \"$ALERA_SUMMARY_FIXTURE_LOG\"\n",
        "if [ -f \"$ALERA_SUMMARY_FIXTURE_LOG.fail\" ]; then echo WRONG_MARKER; else echo ALERA_MODEL_TEST_OK; fi\n"
    );
    std::fs::write(&script,source).unwrap();
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script,std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let log=bin.join("invocations.log");
    let mut paths=vec![bin.clone()];
    #[cfg(windows)]
    if let Some(root)=std::env::var_os("SystemRoot") {paths.push(std::path::PathBuf::from(root).join("System32"));}
    let path=std::env::join_paths(paths).unwrap();
    let shell=dir.path().join("nonexistent-shell");
    let (_host,port)=spawn_host_with_env(dir.path(),&control,"isolated-summary-test",&[
        ("PATH",path.to_str().unwrap()),("PATHEXT",".EXE;.CMD;.BAT;.COM"),("SHELL",shell.to_str().unwrap()),
        ("ALERA_SUMMARY_FIXTURE_LOG",log.to_str().unwrap()),
    ]);
    let (mut writer,mut reader)=connect(port);
    handshake(&mut writer,&mut reader,"isolated-summary-test");
    send(&mut writer,json!({"id":1,"type":"runtimeSettings.update","payload":{"aiTextGeneration":{
        "enabled":true,"agent":"cursor","autoGenerateAgentTitles":false,"autoSummarizeAgentReports":false,
        "promptSettingsByOperation":{"agentWorkReport":{"agent":"pi","model":"fixture/report"}},
        "selectedThinkingByOperation":{"agentWorkReport":{"fixture/report":"low"}},
        "instructionsByOperation":{"agentWorkReport":"PRIVATE_UNSENT_FIXTURE_REPORT"}
    }}}));
    let seeded=read_response(&mut reader,1);
    assert_eq!(seeded["ok"],true);
    let revision=seeded["payload"]["revision"].as_i64().unwrap();
    let request=json!({"revision":revision,"agent":"pi","model":"fixture/report","thinking":"low"});
    let test=|request:Value,confirmed:bool|{
        let mut cmd=alera_core::child_process::windowless_command(env!("CARGO_BIN_EXE_alera"));
        cmd.args(["ai-assist","--no-start","--json","--runtime-dir",dir.path().to_str().unwrap(),"summary-model-test"]);
        if confirmed {cmd.arg("--confirm-test");}
        let mut child=cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let bytes=serde_json::to_vec(&request).unwrap();
        let mut pipe=child.stdin.take().unwrap();
        let _=pipe.write_all(&(bytes.len() as u32).to_le_bytes());
        let _=pipe.write_all(&bytes);
        drop(pipe);
        child.wait_with_output().unwrap()
    };
    assert!(!test(request.clone(),false).status.success());
    let status=|request:Value|{
        let output=test(request,true);
        assert!(output.status.success(),"diagnostic CLI failed: {}",String::from_utf8_lossy(&output.stderr));
        let value:Value=serde_json::from_slice(&output.stdout).unwrap();
        assert!(!String::from_utf8_lossy(&output.stdout).contains("PRIVATE_UNSENT_FIXTURE_REPORT"));
        value
    };
    let mut stale=request.clone();stale["revision"]=json!(revision-1);
    assert_eq!(status(stale)["status"],"settingsChanged");
    let mut wrong=request.clone();wrong["model"]=json!("other-model");
    assert_eq!(status(wrong)["status"],"settingsChanged");
    assert!(!log.exists(),"stale or unconfirmed request invoked the provider");
    let passed=status(request.clone());
    assert_eq!(passed["status"],"passed");
    assert_eq!(passed["request"],request);
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(),1);
    std::fs::write(bin.join("invocations.log.fail"),"").unwrap();
    assert_eq!(status(request.clone())["status"],"unexpectedResponse");
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(),2);
    send(&mut writer,json!({"id":2,"type":"runtimeSettings.get","payload":{}}));
    let saved=read_response(&mut reader,2);
    assert_eq!(saved["payload"]["revision"],revision);
    assert_eq!(saved["payload"]["aiTextGeneration"],seeded["payload"]["aiTextGeneration"]);
}

#[test]
fn native_ai_assist_cli_real_host_cas_and_readback() {
    use std::process::Stdio;
    let dir = tempfile::tempdir().unwrap();
    let control = dir.path().join("host.json");
    let token = "isolated-native-ai-assist-test";
    let (_host, port) = spawn_host(dir.path(), &control, token);
    let (mut writer, mut reader) = connect(port);
    handshake(&mut writer, &mut reader, token);
    let cli = |operation: &str, revision: Option<i64>, edit: Option<Value>| {
        let mut command = alera_core::child_process::windowless_command(env!("CARGO_BIN_EXE_alera"));
        command.args(["ai-assist","--no-start","--json","--runtime-dir",dir.path().to_str().unwrap(),operation])
            .stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(revision) = revision { command.arg("--expected-revision").arg(revision.to_string()); }
        if let Some(edit) = edit {
            let bytes = serde_json::to_vec(&edit).unwrap();
            let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
            let mut input = child.stdin.take().unwrap();
            input.write_all(&(bytes.len() as u32).to_le_bytes()).unwrap();
            input.write_all(&bytes).unwrap();
            drop(input);
            child.wait_with_output().unwrap()
        } else {
            command.stdin(Stdio::null()).output().unwrap()
        }
    };
    let output = cli("settings",None,None);
    assert!(output.status.success(),"initial AI Assist projection failed");
    let initial: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(initial["initialized"],false);
    assert_eq!(initial["agent"],"codex");
    send(&mut writer, json!({"id":1,"type":"runtimeSettings.update","payload":{
        "aiTextGeneration":{"enabled":false,"agent":"claude","autoGenerateAgentTitles":false,
            "customCommand":"fixture-private-command",
            "selectedModelByAgent":{"claude":"seed-model","pi":"untouched-model"},
            "selectedThinkingByModel":{"seed-model":"medium"},
            "selectedThinkingByOperation":{"agentTitle":{"untouched-model":"low"}},
            "promptSettingsByOperation":{"agentTitle":{"agent":"pi","model":"untouched-model"}},
            "instructionsByOperation":{"agentTitle":"fixture-title","commitMessage":"seed commit","branchName":"fixture-private-unrelated"}},
        "textActions":{"actions":[{"id":"keep","name":"Keep","prompt":"unchanged text action"}]}
    }}));
    let seeded = read_response(&mut reader,1);
    assert_eq!(seeded["ok"],true);
    let output = cli("settings",None,None);
    assert!(output.status.success(),"AI Assist settings read failed");
    let snapshot: Value = serde_json::from_slice(&output.stdout).unwrap();
    let revision = snapshot["revision"].as_i64().unwrap();
    assert_eq!(snapshot["initialized"],true);
    assert_eq!(snapshot["agent"],"claude");
    assert_eq!(snapshot["commitInstructions"],"seed commit");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("fixture-private"));
    assert_eq!(snapshot["operations"]["agentTitle"]["instructions"],"fixture-title");
    assert_eq!(snapshot["operations"]["agentTitle"]["model"],"untouched-model");
    let output = cli("settings-edit",Some(revision),Some(json!({
        "operation":"generation","agent":"codex","model":"fixture-code-model","thinking":"high","timeoutSeconds":180
    })));
    assert!(output.status.success(),"Generation update failed: {}",String::from_utf8_lossy(&output.stderr));
    let updated: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(updated["revision"],revision+1);
    assert_eq!(updated["agent"],"codex");
    assert_eq!(updated["enabled"],false);
    assert_eq!(updated["selectedModelByAgent"]["claude"],"seed-model");
    assert_eq!(updated["selectedThinkingByModel"]["fixture-code-model"],"high");
    assert_eq!(updated["timeoutSeconds"],180);
    let stale = cli("settings-edit",Some(revision),Some(json!({"operation":"setEnabled","enabled":true})));
    assert!(!stale.status.success(),"stale Host revision accepted");
    let output = cli("settings-edit",Some(revision+1),Some(json!({
        "operation":"commit","agent":"claude","model":"seed-model","thinking":"max","instructions":"Synthetic 中文 commit instructions"
    })));
    assert!(output.status.success(),"Commit update failed: {}",String::from_utf8_lossy(&output.stderr));
    let committed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(committed["revision"],revision+2);
    assert_eq!(committed["commitAgent"],"claude");
    assert_eq!(committed["commitThinkingByModel"]["seed-model"],"max");
    let invalid = cli("settings-edit",Some(revision+2),Some(json!({
        "operation":"generation","agent":"custom","model":"","thinking":"","timeoutSeconds":180
    })));
    assert!(!invalid.status.success(),"custom command selection accepted");
    let output = cli("settings-edit",Some(revision+2),Some(json!({"operation":"setEnabled","enabled":true})));
    assert!(output.status.success());
    let readback: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(readback["revision"],revision+3);
    assert_eq!(readback["enabled"],true);
    assert_eq!(readback["operations"].as_object().unwrap().len(),7);
    assert_eq!(readback["operations"]["agentTitle"]["instructions"],"fixture-title");
    assert_eq!(readback["operations"]["agentTitle"]["thinkingByModel"]["untouched-model"],"low");
    let mut current_revision=revision+3;
    for (target,agent,model,thinking) in [
        ("mergeConflicts",Some("pi"),"fixture/pi","low"),
        ("pullRequestDetails",Some("claude"),"fixture-pr","high"),
        ("readingDiff",Some("grok"),"fixture-grok","medium"),
        ("workspaceIdentity",None,"","low"),
        ("agentTitle",Some("codex"),"fixture-title-model","medium"),
        ("agentWorkReport",Some("pi"),"fixture-report-model","minimal"),
        ("speechMessage",Some("cursor"),"fixture-speech-model","low"),
    ] {
        let instructions=format!("Synthetic {target} instructions");
        let output=cli("settings-edit",Some(current_revision),Some(json!({
            "operation":"operation","target":target,"agent":agent,"model":model,"thinking":thinking,"instructions":instructions
        })));
        assert!(output.status.success(),"{target} update failed: {}",String::from_utf8_lossy(&output.stderr));
        let actual:Value=serde_json::from_slice(&output.stdout).unwrap();
        current_revision+=1;
        assert_eq!(actual["revision"],current_revision);
        assert_eq!(actual["operations"][target]["instructions"],instructions);
        assert_eq!(actual["operations"][target]["agent"],json!(agent));
        assert_eq!(actual["operations"][target]["model"],if model.is_empty(){Value::Null}else{json!(model)});
        assert_eq!(actual["operations"][target]["thinkingByModel"][if model.is_empty(){"fixture-code-model"}else{model}],thinking);
        assert_eq!(actual["commitInstructions"],"Synthetic 中文 commit instructions");
    }
    for (target,agent) in [("readingDiff","cursor"),("mergeConflicts","custom"),("branchName","codex"),
        ("agentWorkReport","cursor"),("agentWorkReport","custom"),("speechMessage","custom")] {
        let invalid=cli("settings-edit",Some(current_revision),Some(json!({
            "operation":"operation","target":target,"agent":agent,"model":"","thinking":"","instructions":"refuse"
        })));
        assert!(!invalid.status.success(),"unsupported operation/provider accepted");
    }
    let invalid=cli("settings-edit",Some(current_revision),Some(json!({
        "operation":"operation","target":"agentWorkReport","agent":"pi","model":"fixture-report-model","thinking":"arbitrary","instructions":"refuse"
    })));
    assert!(!invalid.status.success(),"unsupported summary reasoning accepted");
    send(&mut writer,json!({"id":2,"type":"runtimeSettings.get","payload":{}}));
    let raw = read_response(&mut reader,2);
    assert_eq!(raw["ok"],true);
    let saved = &raw["payload"];
    let ai = &saved["aiTextGeneration"];
    assert_eq!(ai["customCommand"],"fixture-private-command");
    assert_eq!(ai["instructionsByOperation"]["branchName"],"fixture-private-unrelated");
    assert_eq!(ai["promptSettingsByOperation"]["agentTitle"]["agent"],"codex");
    assert_eq!(ai["promptSettingsByOperation"]["agentWorkReport"]["agent"],"pi");
    assert_eq!(ai["selectedThinkingByOperation"]["agentWorkReport"]["fixture-report-model"],"minimal");
    assert_eq!(ai["promptSettingsByOperation"]["speechMessage"]["agent"],"cursor");
    assert_eq!(ai["autoGenerateAgentTitles"],false);
    assert_eq!(ai["autoSummarizeAgentReports"],false);
    assert_eq!(ai["selectedThinkingByOperation"]["agentTitle"]["untouched-model"],"low");
    assert_eq!(ai["instructionsByOperation"]["commitMessage"],"Synthetic 中文 commit instructions");
    assert_eq!(saved["revision"],current_revision);
    for target in ["mergeConflicts","pullRequestDetails","readingDiff","workspaceIdentity","agentTitle","agentWorkReport","speechMessage"] {
        assert_eq!(ai["instructionsByOperation"][target],format!("Synthetic {target} instructions"));
    }
    assert!(ai["promptSettingsByOperation"].get("workspaceIdentity").is_none());
    assert_eq!(ai["selectedThinkingByOperation"]["workspaceIdentity"]["fixture-code-model"],"low");
    assert_eq!(saved["textActions"]["actions"][0]["prompt"],"unchanged text action");
}
