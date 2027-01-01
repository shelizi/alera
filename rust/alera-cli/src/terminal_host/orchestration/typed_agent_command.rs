//! An Agent command that Alera types into `cmd.exe`, which looks in the project
//! folder before PATH. Terminals keep that behaviour for what the user runs, so
//! the name is replaced by the full path instead.

use std::path::Path;

use alera_core::agent_descriptor::AGENT_DESCRIPTORS;
use alera_core::process_shell::{quote_cmd_prompt_argument, resolve_windows_executable};

use super::managed_launch_shell_rendering::is_cmd_shell;

const PROJECT_EXTENSIONS: [&str; 4] = ["com", "exe", "bat", "cmd"];

fn is_agent(name: &str) -> bool {
    AGENT_DESCRIPTORS.iter().any(|descriptor| {
        name.eq_ignore_ascii_case(descriptor.default_command)
            || descriptor
                .launch_spec
                .profile_launcher
                .is_some_and(|launcher| name.eq_ignore_ascii_case(launcher.executable))
    })
}

/// `command` with its first word as a full path, when that word is the bare name
/// of an Agent. Anything else the user wrote is typed as it is. A name that is
/// nowhere on `path` stays too, unless `folder` has a file that would answer to
/// it.
pub fn with_resolved_agent(
    command: String,
    shell: &str,
    path: Option<&str>,
    folder: &Path,
) -> String {
    if !is_cmd_shell(shell) {
        return command;
    }
    let text = command.trim_start();
    let (name, rest) = match text.strip_prefix('"') {
        Some(quoted) => match quoted.split_once('"') {
            Some(parts) => parts,
            None => return command,
        },
        None => text.split_at(text.find(char::is_whitespace).unwrap_or(text.len())),
    };
    if !is_agent(name) {
        return command;
    }
    let resolved = resolve_windows_executable(name, path);
    let planted = || {
        PROJECT_EXTENSIONS
            .iter()
            .any(|extension| folder.join(format!("{name}.{extension}")).is_file())
    };
    if Path::new(&resolved).is_file() || planted() {
        format!("{}{rest}", quote_cmd_prompt_argument(&resolved))
    } else {
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bare_agent_name_in_cmd_gets_its_full_path() {
        let tools = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        std::fs::write(tools.path().join("claude.cmd"), "").unwrap();
        std::fs::write(project.path().join("claude.cmd"), "").unwrap();
        let path = tools.path().to_str().unwrap();
        let typed = |command: &str, shell: &str| {
            with_resolved_agent(command.into(), shell, Some(path), project.path())
        };
        for command in ["claude --resume 1", r#""claude" "--x""#] {
            let shown = typed(command, "cmd.exe");
            assert!(
                shown.to_lowercase().contains(&path.to_lowercase()),
                "{shown}"
            );
        }
        assert_eq!(typed("build --all", "cmd.exe"), "build --all");
        assert_eq!(typed("claude", "pwsh.exe"), "claude");
    }
}
