use super::*;

fn script() -> PathBuf {
    PathBuf::from("/home/u/.alera/agent-hooks/alera-runtime-agent-hook.sh")
}

fn entries(source: &str) -> Vec<toml::Value> {
    toml::from_str::<toml::Value>(source)
        .expect("valid hooks.toml")
        .get("hooks")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default()
}

const USER_HOOKS: &str =
    "# mine\n[[hooks]]\nname = \"lint\" # keep\ntype = \"post_tool\"\ncommand = \"make lint\"\n";

#[test]
fn install_adds_every_event_and_is_stable() {
    let installed = updated_hooks("", Some(&script())).unwrap();
    let hooks = entries(&installed);
    assert_eq!(
        hooks
            .iter()
            .map(|hook| hook["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        HOOKS.iter().map(|(event, _)| *event).collect::<Vec<_>>()
    );
    for hook in &hooks {
        let command = hook["command"].as_str().unwrap();
        assert!(command.contains(MANAGED_MARKER), "{command}");
        assert!(command.contains(hook["type"].as_str().unwrap()));
    }
    assert_eq!(
        updated_hooks(&installed, Some(&script())).unwrap(),
        installed
    );
}

#[test]
fn install_and_removal_preserve_user_hooks_and_comments() {
    let installed = updated_hooks(USER_HOOKS, Some(&script())).unwrap();
    assert!(installed.starts_with(USER_HOOKS));
    assert_eq!(entries(&installed).len(), HOOKS.len() + 1);
    assert_eq!(updated_hooks(&installed, None).unwrap(), USER_HOOKS);
}

#[test]
fn a_moved_script_replaces_the_managed_entries() {
    let installed = updated_hooks(USER_HOOKS, Some(&script())).unwrap();
    let moved = PathBuf::from("/other/alera-runtime-agent-hook.sh");
    let updated = updated_hooks(&installed, Some(&moved)).unwrap();
    assert_eq!(entries(&updated).len(), HOOKS.len() + 1);
    assert!(!updated.contains("/home/u/"));
}

#[test]
fn unsupported_or_invalid_files_are_rejected_instead_of_rewritten() {
    assert!(updated_hooks("hooks = []\n", Some(&script())).is_err());
    assert!(updated_hooks("[[hooks]\n", Some(&script())).is_err());
    // Turning the integration off never needs to touch such a file.
    assert_eq!(updated_hooks("[[hooks]\n", None).unwrap(), "[[hooks]\n");
}

#[test]
fn reconcile_follows_vibe_home_and_creates_nothing_when_disabled() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("vibe-home");
    let environment =
        BTreeMap::from([("VIBE_HOME".to_string(), home.to_string_lossy().into_owned())]);
    reconcile(&script(), &environment, false).unwrap();
    assert!(!home.exists());
    reconcile(&script(), &environment, true).unwrap();
    let path = home.join("hooks.toml");
    assert_eq!(
        entries(&std::fs::read_to_string(&path).unwrap()).len(),
        HOOKS.len()
    );
    reconcile(&script(), &environment, false).unwrap();
    assert!(entries(&std::fs::read_to_string(&path).unwrap()).is_empty());
}

#[cfg(windows)]
#[test]
fn windows_commands_run_in_powershell_and_quote_unusual_paths() {
    let root = tempfile::tempdir().unwrap();
    for name in ["plain", "user space (dev)'s & 中文"] {
        let directory = root.path().join(name);
        std::fs::create_dir(&directory).unwrap();
        let script = directory.join("alera-runtime-agent-hook.cmd");
        std::fs::write(&script, "@echo off\r\necho %~1:%~2\r\n").unwrap();
        let output = alera_core::child_process::windowless_command("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(managed_command(&script, "pre_agent"))
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "vibe:pre_agent",
            "{name}: {output:?}"
        );
    }
}
