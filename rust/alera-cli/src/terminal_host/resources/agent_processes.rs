//! Recognizes Agent CLIs among the processes a terminal shell is running, so a
//! hand-typed `claude` is identified before it emits its first Hook.

use alera_core::agent_descriptor::AGENT_DESCRIPTORS;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::process_tree::{ProcessIndex, ProcessRow, ShellProcess};

pub struct SessionShellRoot {
    pub session_id: String,
    pub instance_id: u64,
    pub shell: ShellProcess,
}

#[derive(Debug)]
pub struct ObservedSessionAgent {
    pub session_id: String,
    pub instance_id: u64,
    pub agent: Option<&'static str>,
}

/// Install directories of CLIs that run as a script inside a JS runtime, where
/// the process itself is only called `node` or `bun`.
const SCRIPT_PACKAGES: &[(&str, &str)] = &[
    ("/@openai/codex/", "codex"),
    ("/@anthropic-ai/claude-code/", "claude"),
    ("/@github/copilot/", "copilot"),
    ("/cursor-agent/versions/", "cursor"),
    ("/opencode-ai/", "opencode"),
    ("/pi-coding-agent/", "pi"),
    ("/@sourcegraph/amp/", "amp"),
];

/// Sweep the process table once for every shell. Blocking.
pub fn observe_session_agents(roots: Vec<SessionShellRoot>) -> Vec<ObservedSessionAgent> {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().without_tasks(),
    );
    let index = ProcessIndex::build(system.processes().iter().map(|(pid, process)| {
        ProcessRow::topology_only(
            pid.as_u32(),
            process.parent().map(|parent| parent.as_u32()),
            process.start_time(),
        )
    }));
    let trees: Vec<Vec<Pid>> = roots
        .iter()
        .map(|root| {
            if !index.holds(root.shell) {
                return Vec::new();
            }
            index
                .descendants(root.shell.pid)
                .into_iter()
                .map(Pid::from_u32)
                .collect()
        })
        .collect();
    // Command lines cost a read per process, so only the shells' own
    // descendants pay for one.
    let pids: Vec<Pid> = trees.iter().flatten().copied().collect();
    if !pids.is_empty() {
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&pids),
            false,
            ProcessRefreshKind::nothing()
                .without_tasks()
                .with_cmd(UpdateKind::Always),
        );
    }
    roots
        .into_iter()
        .zip(trees)
        .map(|(root, tree)| ObservedSessionAgent {
            session_id: root.session_id,
            instance_id: root.instance_id,
            // Nearest to the shell first: an Agent that delegates to another
            // Agent CLI is still the one the user is talking to.
            agent: tree.iter().find_map(|pid| {
                let process = system.process(*pid)?;
                let arguments: Vec<_> = process
                    .cmd()
                    .iter()
                    .map(|argument| argument.to_string_lossy())
                    .collect();
                agent_for_process(&process.name().to_string_lossy(), &arguments)
            }),
        })
        .collect()
}

fn agent_for_process(name: &str, arguments: &[impl AsRef<str>]) -> Option<&'static str> {
    let name = command_stem(name);
    let invoked = arguments
        .first()
        .map(|argument| command_stem(argument.as_ref()))
        .unwrap_or_default();
    if let Some(agent) = agent_for_command(&name).or_else(|| agent_for_command(&invoked)) {
        return Some(agent);
    }
    // Node renames its main thread on Linux, so either spelling may be the
    // runtime.
    if ![&name, &invoked]
        .iter()
        .any(|command| matches!(command.as_str(), "node" | "bun" | "deno"))
    {
        return None;
    }
    let script = arguments
        .iter()
        .skip(1)
        .map(AsRef::as_ref)
        .find(|argument| !argument.starts_with('-'))?
        .replace('\\', "/")
        .to_ascii_lowercase();
    SCRIPT_PACKAGES
        .iter()
        .find(|(package, _)| script.contains(package))
        .map(|(_, agent)| *agent)
        .or_else(|| agent_for_command(&command_stem(&script)))
}

fn agent_for_command(command: &str) -> Option<&'static str> {
    AGENT_DESCRIPTORS
        .iter()
        .find(|descriptor| descriptor.default_command == command)
        .map(|descriptor| descriptor.id)
}

fn command_stem(command: &str) -> String {
    let base = command
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(command)
        .to_ascii_lowercase();
    base.strip_suffix(".exe").unwrap_or(&base).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: &[&str] = &[];

    #[test]
    fn every_agent_command_is_recognized_by_name() {
        for descriptor in AGENT_DESCRIPTORS {
            let executable = format!("{}.exe", descriptor.default_command);
            assert_eq!(agent_for_process(&executable, NONE), Some(descriptor.id));
            assert_eq!(
                agent_for_process("sh", &[format!("/opt/bin/{}", descriptor.default_command)]),
                Some(descriptor.id)
            );
        }
    }

    #[test]
    fn script_agents_are_recognized_through_their_runtime() {
        for (name, arguments, agent) in [
            (
                "node.exe",
                vec![
                    r"C:\nodejs\node.exe",
                    r"C:\nodejs\bin\\node_modules\@openai\codex\bin\codex.js",
                ],
                "codex",
            ),
            (
                "MainThread",
                vec!["node", "--no-warnings", "/usr/local/bin/copilot"],
                "copilot",
            ),
            (
                "node",
                vec![
                    "node",
                    "/home/u/.local/share/cursor-agent/versions/1/index.js",
                ],
                "cursor",
            ),
        ] {
            assert_eq!(agent_for_process(name, &arguments), Some(agent));
        }
    }

    #[test]
    fn mentioning_an_agent_does_not_make_a_process_one() {
        for (name, arguments) in [
            ("vim", vec!["vim", "claude"]),
            ("node", vec!["node", "server.js", "codex"]),
            ("node", vec!["node", "/repo/codex.js"]),
            ("node", vec!["node"]),
            (
                "node",
                vec!["node", "/m/@github/copilot-language-server/main.js"],
            ),
            ("pwsh.exe", vec!["pwsh", "-NoLogo"]),
        ] {
            assert_eq!(agent_for_process(name, &arguments), None, "{arguments:?}");
        }
    }

    /// A stand-in named after a real Agent, started by hand from a real shell.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn a_command_typed_in_a_shell_is_observed_until_it_exits() {
        use std::process::Stdio;
        use std::time::{Duration, Instant};

        use crate::terminal_host::resources::seal_shell_process;
        use alera_core::child_process::windowless_command;

        let dir = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        let (shell, agent) = (
            std::env::var("ComSpec").unwrap(),
            dir.path().join("claude.exe"),
        );
        #[cfg(not(windows))]
        let (shell, agent) = ("/bin/sh".to_owned(), dir.path().join("claude"));
        std::fs::copy(&shell, &agent).unwrap();
        let mut command = windowless_command(&shell);
        // The explicit path matters: a bare name can resolve through PATH and
        // start the developer's real Agent instead of the stand-in.
        #[cfg(windows)]
        command.args(["/d", "/k", r".\claude.exe", "/d", "/k"]);
        #[cfg(not(windows))]
        command.args(["-c", "./claude; read -r rest"]);
        let mut child = command
            .current_dir(dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let root = seal_shell_process(child.id()).unwrap();
        let wait_for = |expected: Option<&'static str>| {
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                let observed = observe_session_agents(vec![SessionShellRoot {
                    session_id: "s".into(),
                    instance_id: 1,
                    shell: root,
                }]);
                if observed[0].agent == expected {
                    return true;
                }
                if Instant::now() > deadline {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let appeared = wait_for(Some("claude"));
        // Ends the stand-in only; its shell keeps running on the same stdin.
        std::io::Write::write_all(child.stdin.as_mut().unwrap(), b"exit\n").unwrap();
        let disappeared = wait_for(None);
        let shell_survived = child.try_wait().unwrap().is_none();
        drop(child.stdin.take());
        let _ = child.kill();
        let _ = child.wait();
        assert!(appeared, "the typed Agent was never observed");
        assert!(disappeared, "the Agent identity outlived its process");
        assert!(shell_survived);
    }

    #[test]
    fn a_recycled_shell_reports_no_agent() {
        let observed = observe_session_agents(vec![SessionShellRoot {
            session_id: "s".into(),
            instance_id: 7,
            shell: ShellProcess::coarse(std::process::id(), 1),
        }]);
        assert_eq!(observed.len(), 1);
        assert_eq!((observed[0].instance_id, observed[0].agent), (7, None));
    }
}
