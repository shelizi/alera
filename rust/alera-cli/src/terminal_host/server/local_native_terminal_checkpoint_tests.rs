use super::*;
use std::fs;

const A: &str = "550e8400-e29b-41d4-a716-446655440081";
const B: &str = "550e8400-e29b-41d4-a716-446655440082";

fn fixture_tab(agent: &str, native: &str, cwd: &Path, path: &Path) -> WorkspaceTabRecord {
    let mut tab = WorkspaceTabRecord {
        id: "t1".into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "fixture".into(),
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
        payload: serde_json::json!({"agentType":agent,"spawnOnCreate":true,"initialPrompt":"must never be replayed"}),
    };
    let mut title = AgentTitleState::new(true);
    assert!(title.observe(agent, Some(native), "fixture input", 0));
    title.closed = true;
    title.local_native_terminal_checkpoint = Some(LocalNativeTerminalCheckpoint {
        transcript: path.to_string_lossy().into_owned(),
        cwd: cwd.to_string_lossy().into_owned(),
        grok_launcher: None,
    });
    title.write(&mut tab);
    tab
}

fn folder(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::create_dir_all(&path).unwrap();
    canonical_path(path).unwrap()
}

fn fixture_launcher(dir: &Path, agent: &str) -> ManagedAgentLaunch {
    let file = dir.join(if cfg!(windows) {
        format!("{agent}.exe")
    } else {
        agent.to_owned()
    });
    fs::write(&file, b"\x7fELF fixture").unwrap();
    ManagedAgentLaunch {
        executable: file.to_string_lossy().into_owned(),
        arguments: vec!["--model".into(), "fixture-model".into()],
    }
}

fn agy_transcript(config: &Path, native: &str) -> PathBuf {
    let dir = folder(
        config,
        &format!("antigravity-cli/brain/{native}/.system_generated/logs"),
    );
    let path = dir.join("transcript.jsonl");
    fs::write(&path, b"{}\n").unwrap();
    path
}

fn grok_update(root: &Path, cwd: &Path, native: &str, stored_native: &str) -> PathBuf {
    let encoded: String = cwd
        .to_str()
        .unwrap()
        .bytes()
        .map(|b| format!("%{b:02X}"))
        .collect();
    let dir = folder(root, &format!("sessions/{encoded}/{native}"));
    // This is the native session/update envelope, not a generic hook alias.
    let row = serde_json::json!({"jsonrpc":"2.0","method":"session/update",
      "params":{"sessionId":stored_native,"update":{"sessionUpdate":"turn_completed"}}});
    let path = dir.join("updates.jsonl");
    fs::write(&path, format!("{row}\n")).unwrap();
    path
}

#[test]
fn agy_uses_only_registered_workspace_and_the_exact_selected_portable_or_explicit_root() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = folder(dir.path(), "work");
    let other = folder(dir.path(), "work2");
    let bin = folder(dir.path(), "bin");
    let home_a = folder(dir.path(), "gemini a");
    let home_b = folder(dir.path(), "gemini b");
    let own = agy_transcript(&home_a, A);
    let _other_account = agy_transcript(&home_b, A);
    let _newer = agy_transcript(&home_a, B);
    let tab = fixture_tab("agy", A, &cwd, &own);
    let mut launch = fixture_launcher(&bin, "agy");
    launch
        .arguments
        .push(format!("--gemini_dir={}", home_a.display()));
    let env = BTreeMap::new();
    let candidate =
        prepare_exact_local_hook_resume(&tab, "agy", launch.clone(), &cwd, &env).unwrap();
    assert_eq!(&candidate.launch.arguments[3..], ["--conversation", A]);

    let mut with_name = launch.clone();
    let model = ["--model", "gemini-4-neon-high\tGemini Neon (High)"];
    with_name.arguments.extend(model.map(str::to_owned));
    let resumed = prepare_exact_local_hook_resume(&tab, "agy", with_name, &cwd, &env).unwrap();
    let id = "gemini-4-neon-high".to_owned();
    assert!(resumed.launch.arguments.contains(&id));
    assert!(prepare_exact_local_hook_resume(&tab, "agy", launch.clone(), &other, &env).is_err());

    let mut changed_root = launch.clone();
    changed_root.arguments[2] = format!("--gemini_dir={}", home_b.display());
    assert!(prepare_exact_local_hook_resume(&tab, "agy", changed_root, &cwd, &env).is_err());

    let mut ssh = tab.clone();
    ssh.payload["agyAccountId"] = serde_json::json!("other");
    assert!(prepare_exact_local_hook_resume(&ssh, "agy", launch.clone(), &cwd, &env).is_err());
    let mut conflict = launch.clone();
    conflict.arguments.push("--resume".into());
    assert!(prepare_exact_local_hook_resume(&tab, "agy", conflict, &cwd, &env).is_err());
    fs::remove_file(own).unwrap();
    assert!(prepare_exact_local_hook_resume(&tab, "agy", launch, &cwd, &env).is_err());
}

#[cfg(windows)]
#[test]
fn agy_selected_scoop_wrapper_selects_its_own_root_only() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = folder(dir.path(), "work");
    let bin = folder(dir.path(), "bin");
    let portable = bin.join("data").join("gemini");
    let other = folder(dir.path(), "other");
    let matching = agy_transcript(&portable, A);
    let wrong = agy_transcript(&other, A);
    let wrapper = bin.join("agy.cmd");
    fs::write(&wrapper, b"@echo off\nset \"AGY_PORTABLE_DATA_DIR=%~dp0data\\gemini\"\n\"%~dp0agy.exe\" --gemini_dir=\"%AGY_PORTABLE_DATA_DIR%\" %*\n").unwrap();
    let launch = ManagedAgentLaunch {
        executable: wrapper.to_str().unwrap().to_owned(),
        arguments: vec![],
    };
    let env = BTreeMap::new();
    let tab = fixture_tab("agy", A, &cwd, &matching);
    let other_tab = fixture_tab("agy", A, &cwd, &wrong);
    assert!(prepare_exact_local_hook_resume(&tab, "agy", launch.clone(), &cwd, &env).is_ok());
    assert!(prepare_exact_local_hook_resume(&other_tab, "agy", launch, &cwd, &env).is_err());
}

#[test]
fn grok_uses_exact_saved_uuid_home_and_workspace_never_title_or_new_id() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = folder(dir.path(), "work demo");
    let other_cwd = folder(dir.path(), "sibling");
    let home = folder(dir.path(), "grok home");
    let other_home = folder(dir.path(), "other home");
    let bin = folder(dir.path(), "bin");
    let own = grok_update(&home, &cwd, A, A);
    let _newer = grok_update(&home, &cwd, B, B);
    let _wrong_account = grok_update(&other_home, &cwd, A, A);
    let mut environment = BTreeMap::from([
        ("GROK_HOME".into(), home.to_str().unwrap().to_owned()),
        (
            if cfg!(windows) { "USERPROFILE" } else { "HOME" }.into(),
            dir.path().to_str().unwrap().to_owned(),
        ),
    ]);
    let launch = fixture_launcher(&bin, "grok");
    let mut tab = fixture_tab("grok", A, &cwd, &own);
    bind_grok_launcher(&mut tab, &launch.executable);
    let resumed =
        prepare_exact_local_hook_resume(&tab, "grok", launch.clone(), &cwd, &environment).unwrap();
    assert_eq!(
        resumed.launch.arguments,
        ["--model", "fixture-model", "--resume", A]
    );
    assert_eq!(resumed.grok_home.as_deref(), home.to_str());

    let mut wrong = fixture_tab("grok", A, &other_cwd, &own);
    bind_grok_launcher(&mut wrong, &launch.executable);
    assert!(
        prepare_exact_local_hook_resume(&wrong, "grok", launch.clone(), &other_cwd, &environment)
            .is_err()
    );
    environment.insert("GROK_HOME".into(), other_home.to_str().unwrap().to_owned());
    assert!(
        prepare_exact_local_hook_resume(&tab, "grok", launch.clone(), &cwd, &environment).is_err()
    );
    environment.insert("GROK_HOME".into(), home.to_str().unwrap().to_owned());
    let _duplicate = grok_update(&home, &other_cwd, A, A);
    assert!(prepare_exact_local_hook_resume(&tab, "grok", launch, &cwd, &environment).is_err());
}

#[test]
fn old_grok_alias_without_authoritative_checkpoint_is_preserved_but_never_resumed() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = folder(dir.path(), "work");
    let home = folder(dir.path(), "home");
    let own = grok_update(&home, &cwd, A, B);
    let bin = folder(dir.path(), "bin");
    let mut tab = fixture_tab("grok", A, &cwd, &own);
    let env = BTreeMap::from([("GROK_HOME".into(), home.to_str().unwrap().to_owned())]);
    let launch = fixture_launcher(&bin, "grok");
    assert!(prepare_exact_local_hook_resume(&tab, "grok", launch.clone(), &cwd, &env).is_err());
    let mut title = AgentTitleState::read(&tab).unwrap();
    title.local_native_terminal_checkpoint = None;
    title.write(&mut tab);
    assert_eq!(saved_local_hook_resume(&tab), Some("grok"));
    assert!(prepare_exact_local_hook_resume(&tab, "grok", launch, &cwd, &env).is_err());
    assert_eq!(
        grok_hook_id(&serde_json::json!({"thread_id":A,"conversation_id":A})),
        None
    );
    assert_eq!(
        grok_hook_id(&serde_json::json!({"sessionId":A,"session_id":B})),
        None
    );
    assert_eq!(
        grok_hook_id(&serde_json::json!({"sessionId":A,"session_id":A})),
        Some(A)
    );
    assert_eq!(
        grok_hook_id(&serde_json::json!({"session_id":"a title"})),
        None
    );

    tab.payload["automationOwned"] = serde_json::json!(true);
    assert_eq!(saved_local_hook_resume(&tab), None);
}

fn bind_grok_launcher(tab: &mut WorkspaceTabRecord, executable: &str) {
    let mut title = AgentTitleState::read(tab).unwrap();
    title
        .local_native_terminal_checkpoint
        .as_mut()
        .unwrap()
        .grok_launcher = Some(executable.to_owned());
    title.write(tab);
}

#[cfg(windows)]
fn fixture_scoop_grok(directory: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let bin = folder(directory, "grok_portable/version/bin");
    let package = bin.parent().unwrap();
    fs::write(package.join("grok.exe"), b"fixture").unwrap();
    let wrapper = bin.join("grok.cmd");
    fs::write(
        &wrapper,
        b"@echo off\nsetlocal\ncall \"%~dp0_grok-env.cmd\"\n\"%GROK_PORTABLE_ROOT%\\grok.exe\" %*\nexit /b %ERRORLEVEL%\n",
    )
    .unwrap();
    let helper = bin.join("_grok-env.cmd");
    fs::write(
        helper,
        concat!(
            "@echo off\n",
            "set \"GROK_PORTABLE_ROOT=%~dp0..\"\n",
            "for %%I in (\"%GROK_PORTABLE_ROOT%\") do set \"GROK_PORTABLE_ROOT=%%~fI\"\n",
            "set \"USERPROFILE=%GROK_PORTABLE_ROOT%\\data\\home\"\n",
            "set \"HOME=%GROK_PORTABLE_ROOT%\\data\\home\"\n",
            "set \"APPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Roaming\"\n",
            "set \"LOCALAPPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Local\"\n",
            "set \"GROK_BIN_DIR=%GROK_PORTABLE_ROOT%\"\n",
            "set \"GROK_HOME=%USERPROFILE%\\.grok\"\n",
            "for /d %%G in (\"%GROK_PORTABLE_ROOT%\\runtime\\git\\*\") do if exist \"%%~fG\\cmd\\git.exe\" set \"PATH=%%~fG\\cmd;%PATH%\"\n",
            "set \"GROK_CHANNEL=stable\"\n",
            "if not exist \"%USERPROFILE%\\.grok\" mkdir \"%USERPROFILE%\\.grok\" 2>nul\n",
            "if not exist \"%APPDATA%\" mkdir \"%APPDATA%\" 2>nul\n",
            "if not exist \"%LOCALAPPDATA%\" mkdir \"%LOCALAPPDATA%\" 2>nul\n",
        ),
    )
    .unwrap();
    let shim = folder(directory, "shims").join("grok.cmd");
    fs::write(&shim, format!("@\"{}\" %*\n", wrapper.display())).unwrap();
    let home = folder(package, "data/home/.grok");
    (shim, wrapper, home)
}

#[cfg(windows)]
#[test]
fn grok_portable_keeps_verified_wrapper_and_does_not_reuse_host_default_home() {
    let dir = tempfile::tempdir().unwrap();
    let (shim, wrapper, home) = fixture_scoop_grok(dir.path());
    let host_home = folder(dir.path(), "different host home");
    let cwd = folder(dir.path(), "project");
    let own = grok_update(&home, &cwd, A, A);
    let _wrong_account = grok_update(&host_home, &cwd, A, A);
    let env = BTreeMap::from([("GROK_HOME".into(), host_home.to_str().unwrap().to_owned())]);
    let mut tab = fixture_tab("grok", A, &cwd, &own);
    bind_grok_launcher(&mut tab, wrapper.to_str().unwrap());
    let launch = ManagedAgentLaunch {
        executable: shim.to_str().unwrap().to_owned(),
        arguments: vec![],
    };
    let result = prepare_exact_local_hook_resume(&tab, "grok", launch.clone(), &cwd, &env).unwrap();
    assert_eq!(Path::new(&result.launch.executable), wrapper);
    assert_eq!(result.launch.arguments, ["--resume", A]);
    assert_eq!(result.grok_home.as_deref(), home.to_str());
    assert!(result.grok_portable);

    let mut wrong = fixture_tab("grok", A, &cwd, &_wrong_account);
    bind_grok_launcher(&mut wrong, wrapper.to_str().unwrap());
    assert!(prepare_exact_local_hook_resume(&wrong, "grok", launch.clone(), &cwd, &env).is_err());
    let helpers = wrapper.parent().unwrap().join("_grok-env.cmd");
    let mut altered = fs::read_to_string(&helpers).unwrap();
    altered.push_str("if defined GROK_HOME set GROK_HOME=other-profile\n");
    fs::write(helpers, altered).unwrap();
    assert!(prepare_exact_local_hook_resume(&tab, "grok", launch, &cwd, &env).is_err());
}

#[cfg(windows)]
#[tokio::test]
async fn grok_native_hook_persists_first_conversation_among_same_title_sessions() {
    use crate::agent_status::AgentHookEvent;
    use crate::terminal_host::server::actor_test_harness::test_actor;
    use crate::terminal_host::session::Session;
    use alera_core::runtime::{Project, ProjectKind, Workspace};
    use std::collections::HashMap;

    let dir = tempfile::tempdir().unwrap();
    let cwd = folder(dir.path(), "project");
    let other = folder(dir.path(), "different working tree");
    let (shim, wrapper, home) = fixture_scoop_grok(dir.path());
    let first = grok_update(&home, &cwd, A, A);
    let second = grok_update(&home, &cwd, B, B);
    for path in [&first, &second] {
        fs::write(
            path.parent().unwrap().join("summary.json"),
            b"{\"title\":\"Same title\"}\n",
        )
        .unwrap();
    }
    let mut actor = test_actor(
        &dir,
        HashMap::new(),
        HashMap::from([("s1".to_owned(), Session::driver_test_stub("s1", 80, 24))]),
    )
    .await;
    let now = chrono::Utc::now();
    actor
        .runtime_store
        .upsert_project(Project {
            id: "project".into(),
            name: "Fixture".into(),
            repo_path: cwd.to_str().unwrap().to_owned(),
            created_at: now,
            updated_at: now,
            kind: ProjectKind::Folder,
        })
        .await
        .unwrap();
    let workspace: Workspace = serde_json::from_value(serde_json::json!({
        "id":"workspace","projectId":"project","instanceId":"instance-a","hostId":"local",
        "name":"Workspace","path":cwd,
        "createdAt":now,"updatedAt":now,"kind":"main","status":"active","reusesExistingBranch":false,
    })).unwrap();
    actor
        .runtime_store
        .upsert_workspace(workspace)
        .await
        .unwrap();
    let launch = ManagedAgentLaunch {
        executable: shim.to_str().unwrap().to_owned(),
        arguments: vec![],
    };
    let mut tab = fixture_tab("grok", A, &cwd, &first);
    let mut state = AgentTitleState::new(false);
    state.local_native_terminal_launch_started = Some("grok".to_owned());
    state.write(&mut tab);
    tab.id = "tab-s1".to_owned();
    tab.payload["terminalSessionId"] = serde_json::json!("s1");
    tab.payload["initialManagedAgentLaunch"] = serde_json::to_value(launch.clone()).unwrap();
    actor.runtime_store.upsert_workspace_tab(tab).await.unwrap();
    let event = |name: &str, payload: serde_json::Value| AgentHookEvent {
        terminal_session_id: "s1".into(),
        workspace_id: "workspace".into(),
        tab_id: "tab-s1".into(),
        agent_type: "grok".into(),
        event_name: Some(name.into()),
        payload,
    };
    // Built-in worker owns "workspace"/"tab-s1"; a forged early envelope for
    // another project can't bind the saved conversation even with the right UUID.
    actor
        .handle_agent_hook_event(event(
            "SessionStart",
            serde_json::json!({
                "sessionId":A,"cwd":cwd,"workspaceRoot":other,"transcriptPath":first,
            }),
        ))
        .await;
    let rejected = actor
        .runtime_store
        .find_workspace_tab("tab-s1")
        .await
        .unwrap()
        .unwrap();
    assert!(
        AgentTitleState::read(&rejected)
            .unwrap()
            .local_native_terminal_checkpoint
            .is_none()
    );
    actor
        .handle_agent_hook_event(event(
            "SessionStart",
            serde_json::json!({
                "sessionId":A,"cwd":cwd,"workspaceRoot":cwd,"transcriptPath":first,
            }),
        ))
        .await;
    actor
        .handle_agent_hook_event(event("Notification", serde_json::json!({"threadId":B})))
        .await;
    for (name, payload) in [
        (
            "SessionStart",
            serde_json::json!({"sessionId":B,"cwd":cwd,"workspaceRoot":cwd}),
        ),
        (
            "SessionStart",
            serde_json::json!({"sessionId":B,"cwd":cwd,"workspaceRoot":cwd,"transcriptPath":second}),
        ),
        (
            "SessionEnd",
            serde_json::json!({"sessionId":B,"cwd":cwd,"workspaceRoot":cwd,"transcriptPath":second}),
        ),
    ] {
        actor.handle_agent_hook_event(event(name, payload)).await;
        let retained = actor
            .runtime_store
            .find_workspace_tab("tab-s1")
            .await
            .unwrap()
            .unwrap();
        let retained = AgentTitleState::read(&retained).unwrap();
        assert_eq!(retained.native_id.as_deref(), Some(A));
        assert!(!retained.closed);
        assert_eq!(
            retained
                .local_native_terminal_checkpoint
                .unwrap()
                .transcript,
            first.to_str().unwrap()
        );
    }
    actor
        .handle_agent_hook_event(event(
            "SessionEnd",
            serde_json::json!({
                "sessionId":A,"cwd":cwd,"workspaceRoot":cwd,"transcriptPath":first,
            }),
        ))
        .await;
    actor.handle_session_exit("s1".into(), 0).await;
    drop(actor);

    let cold_host = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let saved = cold_host
        .runtime_store
        .find_workspace_tab("tab-s1")
        .await
        .unwrap()
        .unwrap();
    let saved_state = AgentTitleState::read(&saved).unwrap();
    assert_eq!(saved_state.native_id.as_deref(), Some(A));
    assert!(saved_state.closed);
    assert_eq!(
        saved_state
            .local_native_terminal_checkpoint
            .unwrap()
            .transcript,
        first.to_str().unwrap()
    );
    let host_home = folder(dir.path(), "irrelevant host profile");
    let env = BTreeMap::from([("GROK_HOME".into(), host_home.to_str().unwrap().to_owned())]);
    let next = prepare_exact_local_hook_resume(&saved, "grok", launch, &cwd, &env).unwrap();
    assert_eq!(Path::new(&next.launch.executable), wrapper);
    assert_eq!(next.launch.arguments, ["--resume", A]);
}
