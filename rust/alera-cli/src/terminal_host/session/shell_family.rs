//! Which quoting text typed into a terminal needs, from the shell it was
//! started with. A shell started by hand inside it is not seen.

use crate::terminal_host::protocol::TerminalHostLaunch;

/// `cmd`, `powershell`, `posix`, or nothing for a program that is none of them.
pub(super) fn launch_shell_family(launch: &TerminalHostLaunch) -> Option<&'static str> {
    let mut program = program_name(&launch.shell);
    // A launch with a working directory runs `sh -c "cd ...; exec '<shell>'"`.
    if let ("sh", [flag, script]) = (program.as_str(), launch.arguments.as_slice()) {
        let started = script
            .rsplit_once("exec '")
            .and_then(|(_, rest)| rest.split_once('\''));
        if let (true, Some((shell, _))) = (flag == "-c", started) {
            program = program_name(shell);
        }
    }
    match program.as_str() {
        "cmd" => Some("cmd"),
        "powershell" | "pwsh" => Some("powershell"),
        "sh" | "bash" | "zsh" | "fish" | "dash" | "ksh" => Some("posix"),
        _ => None,
    }
}

fn program_name(path: &str) -> String {
    let normalized = path.replace('\\', "/").to_ascii_lowercase();
    let name = normalized.rsplit('/').next().unwrap_or_default();
    name.strip_suffix(".exe").unwrap_or(name).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn family(shell: &str, arguments: &[&str]) -> Option<&'static str> {
        launch_shell_family(&TerminalHostLaunch {
            label: "shell".into(),
            shell: shell.into(),
            arguments: arguments.iter().map(|value| value.to_string()).collect(),
            environment: Default::default(),
        })
    }

    #[test]
    fn a_launch_names_the_quoting_of_its_shell() {
        assert_eq!(family(r"C:\Windows\System32\cmd.exe", &["/d"]), Some("cmd"));
        assert_eq!(
            family(r"C:\Program Files\PowerShell\7\pwsh.exe", &[]),
            Some("powershell")
        );
        assert_eq!(family("/usr/bin/bash", &[]), Some("posix"));
        assert_eq!(
            family("/bin/sh", &["-c", "cd '/a' || true; exec '/bin/zsh' '-l'"]),
            Some("posix")
        );
        assert_eq!(
            family("/bin/sh", &["-c", "cd '/a' || true; exec '/usr/bin/nu'"]),
            None
        );
        assert_eq!(family("claude", &[]), None);
    }
}
