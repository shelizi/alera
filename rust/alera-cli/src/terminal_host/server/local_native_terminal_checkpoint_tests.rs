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
    });
    title.write(&mut tab);
    tab
}

fn folder(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::create_dir_all(&path).unwrap();
    dunce::canonicalize(path).unwrap()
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
    let mut environment = BTreeMap::from([("GROK_HOME".into(), home.to_str().unwrap().to_owned())]);
    let launch = fixture_launcher(&bin, "grok");
    let tab = fixture_tab("grok", A, &cwd, &own);
    let resumed =
        prepare_exact_local_hook_resume(&tab, "grok", launch.clone(), &cwd, &environment).unwrap();
    assert_eq!(
        resumed.launch.arguments,
        ["--model", "fixture-model", "--resume", A]
    );
    assert_eq!(resumed.grok_home.as_deref(), home.to_str());

    let wrong = fixture_tab("grok", A, &other_cwd, &own);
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

#[cfg(windows)]
#[test]
fn grok_known_portable_redirect_resolves_to_native_exe_without_executing_scripts() {
    let dir = tempfile::tempdir().unwrap();
    let bin = folder(dir.path(), "grok_portable/version/bin");
    let exe = bin.parent().unwrap().join("grok.exe");
    fs::write(&exe, b"fixture").unwrap();
    let target = bin.join("grok.cmd");
    fs::write(
        &target,
        b"setlocal\n\"%GROK_PORTABLE_ROOT%\\grok.exe\" %*\n",
    )
    .unwrap();
    let shim = folder(dir.path(), "shims").join("grok.cmd");
    fs::write(&shim, format!("@\"{}\" %*\n", target.display())).unwrap();
    assert_eq!(grok_binary(shim.clone()), Some(exe));
    fs::write(target, b"@echo custom\n").unwrap();
    assert_eq!(grok_binary(shim), None);
}
