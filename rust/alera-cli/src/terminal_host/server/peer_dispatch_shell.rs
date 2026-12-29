//! The shell one cross-host launch actually starts.
//!
//! Managed and command-mode lines are both quoted for `interactive_shell`, and
//! the PTY is `launch.shell`. On Windows those two are replaced together, before
//! either path runs, so the user's cmd.exe preference never sees the task text.

use std::path::Path;

use super::terminal_launch_defaults::DefaultTerminalLaunch;

pub(super) const SHELL_NOT_SUPPORTED: &str = "shell_not_supported";
pub(super) const SHELL_NOT_SUPPORTED_MESSAGE: &str =
    "PowerShell is not available, so this computer cannot run work from another computer.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PeerDispatchShell {
    pub executable: String,
    pub arguments: Vec<String>,
}

#[derive(Debug)]
enum Choice {
    Use(PeerDispatchShell),
    Keep,
    Refuse,
}

enum ForcedShell {
    Missing,
    Path(String),
}

/// `Err` means this launch would fall through to cmd.exe. The caller starts nothing.
pub(super) fn use_powershell_for_peer_dispatch(
    launch: &mut DefaultTerminalLaunch,
    workspace: &Path,
) -> Result<(), ()> {
    match decision(cfg!(windows), &launch.interactive_shell, lookup(workspace)) {
        Choice::Use(shell) => {
            launch.launch.shell.clone_from(&shell.executable);
            launch.launch.arguments.clone_from(&shell.arguments);
            launch.interactive_shell = shell.executable;
            Ok(())
        }
        Choice::Keep => Ok(()),
        Choice::Refuse => Err(()),
    }
}

fn decision(windows: bool, interactive_shell: &str, found: Option<PeerDispatchShell>) -> Choice {
    if !windows {
        return Choice::Keep;
    }
    match found {
        Some(shell) => Choice::Use(shell),
        None if crate::terminal_host::orchestration::managed_launch_shell_rendering::is_cmd_shell(
            interactive_shell,
        ) =>
        {
            Choice::Refuse
        }
        None => Choice::Keep,
    }
}

fn lookup(workspace: &Path) -> Option<PeerDispatchShell> {
    match forced_shell() {
        Some(ForcedShell::Missing) => None,
        Some(ForcedShell::Path(path)) => Some(PeerDispatchShell {
            executable: path,
            arguments: vec!["-NoLogo".into(), "-NoProfile".into()],
        }),
        None => find_installed(workspace),
    }
}

fn forced_shell() -> Option<ForcedShell> {
    // Tests name a missing install or one executable. Production ignores this.
    #[cfg(test)]
    if let Ok(value) = std::env::var("ALERA_TEST_PEER_POWERSHELL") {
        if value == "missing" {
            return Some(ForcedShell::Missing);
        }
        if !value.is_empty() {
            return Some(ForcedShell::Path(value));
        }
    }
    None
}

fn find_installed(workspace: &Path) -> Option<PeerDispatchShell> {
    #[cfg(windows)]
    {
        let shell = alera_core::windows_terminal_shell::resolve_peer_powershell(workspace).ok()?;
        return Some(PeerDispatchShell {
            executable: shell.executable.to_string_lossy().into_owned(),
            arguments: shell.arguments,
        });
    }
    #[cfg(not(windows))]
    {
        let _ = workspace;
        None
    }
}

#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PeerLaunchNote {
    pub shell: String,
    pub arguments: Vec<String>,
    pub command: String,
}

#[cfg(test)]
static PEER_LAUNCH_NOTE: std::sync::Mutex<Option<PeerLaunchNote>> = std::sync::Mutex::new(None);

#[cfg(test)]
pub(super) fn note_peer_launch(shell: &str, arguments: &[String], command: &str) {
    *PEER_LAUNCH_NOTE.lock().expect("peer launch note") = Some(PeerLaunchNote {
        shell: shell.to_string(),
        arguments: arguments.to_vec(),
        command: command.to_string(),
    });
}

#[cfg(test)]
pub(super) fn take_peer_launch_note() -> Option<PeerLaunchNote> {
    PEER_LAUNCH_NOTE.lock().expect("peer launch note").take()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(executable: &str) -> PeerDispatchShell {
        PeerDispatchShell {
            executable: executable.into(),
            arguments: vec!["-NoLogo".into(), "-NoProfile".into()],
        }
    }

    #[test]
    fn peer_dispatch_windows_cmd_preference_uses_powershell() {
        let found = shell(r"C:\Program Files\PowerShell\7\pwsh.exe");
        match decision(true, r"C:\Windows\System32\cmd.exe", Some(found.clone())) {
            Choice::Use(chosen) => {
                assert_eq!(chosen, found);
                assert!(!crate::terminal_host::orchestration::managed_launch_shell_rendering::is_cmd_shell(
                    &chosen.executable
                ));
            }
            other => panic!("expected PowerShell, got {other:?}"),
        }
    }

    #[test]
    fn peer_dispatch_refuses_only_when_powershell_is_missing_and_cmd_remains() {
        assert!(matches!(
            decision(true, "cmd.exe", None),
            Choice::Refuse
        ));
        assert!(matches!(
            decision(true, r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", None),
            Choice::Keep
        ));
        assert!(matches!(
            decision(false, "cmd.exe", None),
            Choice::Keep
        ));
    }

    #[cfg(windows)]
    #[test]
    fn peer_dispatch_powershell_delivers_metacharacters_literally() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let shell = alera_core::windows_terminal_shell::resolve_peer_powershell(&workspace)
            .expect("this computer has PowerShell");
        assert_eq!(shell.arguments, ["-NoLogo", "-NoProfile"]);
        let executable = shell.executable.to_string_lossy().into_owned();
        assert!(!crate::terminal_host::orchestration::managed_launch_shell_rendering::is_cmd_shell(
            &executable
        ));
        let prompt = "say %USERNAME% !VAR! \"quoted\" & echo BROKEN";
        let descriptor = alera_core::agent_descriptor::agent_descriptor("codex").unwrap();
        let command = crate::terminal_host::orchestration::agent_startup_command::command_with_initial_prompt(
            descriptor,
            "codex",
            prompt,
            &executable,
        );
        let quoted = command.split_once(" -- ").expect("prompt token").1;
        assert!(quoted.starts_with('\'') && quoted.ends_with('\''), "{command}");
        assert!(quoted.contains("%USERNAME%"), "{quoted}");
        assert!(quoted.contains("!VAR!"), "{quoted}");
        assert!(quoted.contains("\"quoted\""), "{quoted}");
        assert!(quoted.contains("& echo BROKEN"), "{quoted}");
        assert!(!quoted.contains("\"\""), "{quoted}");
        let script = format!("Write-Output {quoted}\n");
        let mut child = alera_core::child_process::windowless_command(&shell.executable);
        child
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "-"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = child.spawn().expect("powershell");
        {
            use std::io::Write;
            child
                .stdin
                .take()
                .unwrap()
                .write_all(script.as_bytes())
                .unwrap();
        }
        let output = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "status {:?} stdout {stdout} stderr {stderr}",
            output.status.code()
        );
        assert_eq!(stdout.trim(), prompt, "stderr {stderr}");
    }
}
