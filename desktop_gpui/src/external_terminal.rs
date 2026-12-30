//! External emulator launch plans for the existing Host PTY. No shell input
//! is constructed from an Agent's title; only quoted paths and fixed CLI flags.
use serde::Deserialize;
use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExternalAttachTarget {
    pub handle: String,
    pub workspace_id: String,
    pub tab_id: String,
    pub pty_instance: String,
    pub working_directory: PathBuf,
}

pub(crate) fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

impl ExternalAttachTarget {
    pub(crate) fn parse(
        value: serde_json::Value,
        handle: &str,
        workspace: &str,
        tab: &str,
    ) -> io::Result<Self> {
        let target: Self = serde_json::from_value(value).map_err(|_| {
            io::Error::new(ErrorKind::InvalidData, "Invalid external terminal target")
        })?;
        let valid_instance = target.pty_instance.len() <= 64
            && target
                .pty_instance
                .split_once(':')
                .is_some_and(|(epoch, instance)| {
                    uuid::Uuid::parse_str(epoch).is_ok()
                        && instance.parse::<u64>().is_ok_and(|number| number > 0)
                });
        if target.handle != handle
            || target.workspace_id != workspace
            || target.tab_id != tab
            || ![handle, workspace, tab].iter().all(|id| valid_id(id))
            || !valid_instance
            || !safe_path(&target.working_directory)
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "External terminal identity readback mismatch",
            ));
        }
        Ok(target)
    }

    fn arguments(&self, runtime_dir: &Path) -> Vec<OsString> {
        vec![
            "terminal".into(),
            "--no-start".into(),
            "--runtime-dir".into(),
            runtime_dir.as_os_str().to_owned(),
            "attach-verified".into(),
            format!("--handle={}", self.handle).into(),
            format!("--expected-workspace-id={}", self.workspace_id).into(),
            format!("--expected-tab-id={}", self.tab_id).into(),
            format!("--expected-pty-instance={}", self.pty_instance).into(),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Emulator {
    WindowsTerminal,
    GitBash,
    MacTerminal,
    LinuxTerminal,
}

impl Emulator {
    fn label(self) -> &'static str {
        match self {
            Self::WindowsTerminal => "Windows Terminal",
            Self::GitBash => "Git Bash",
            Self::MacTerminal => "Terminal",
            Self::LinuxTerminal => "Linux Terminal",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Invocation {
    executable: PathBuf,
    arguments: Vec<OsString>,
    directory: Option<PathBuf>,
}

fn safe_path(path: &Path) -> bool {
    path.to_str().is_some_and(|value| {
        !value.is_empty() && value.len() <= 32_768 && !value.chars().any(char::is_control)
    })
}

fn posix_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn posix_attach_command(
    executable: &Path,
    arguments: &[OsString],
    directory: &Path,
    git_bash: bool,
) -> io::Result<String> {
    let path = |path: &Path| -> io::Result<String> {
        let text = path.to_str().ok_or_else(|| {
            io::Error::new(
                ErrorKind::InvalidInput,
                "External terminal path is not Unicode",
            )
        })?;
        Ok(if git_bash {
            text.replace('\\', "/")
        } else {
            text.to_owned()
        })
    };
    let cli = path(executable)?;
    let cwd = path(directory)?;
    let arguments = arguments
        .iter()
        .map(|argument| {
            argument.to_str().map(posix_quote).ok_or_else(|| {
                io::Error::new(
                    ErrorKind::InvalidInput,
                    "Invalid external terminal argument",
                )
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    let launcher = if git_bash {
        // Native console APIs need a Windows console even under Mintty.
        // Do not let MSYS rewrite Windows runtime paths or opaque IDs.
        "exec env MSYS2_ARG_CONV_EXCL='*' /usr/bin/winpty.exe"
    } else {
        "exec"
    };
    Ok(format!(
        "cd {} && {launcher} {} {}",
        posix_quote(&cwd),
        posix_quote(&cli),
        arguments.join(" ")
    ))
}

fn build_invocation(
    emulator: Emulator,
    terminal: &Path,
    cli: &Path,
    runtime_dir: &Path,
    directory: &Path,
    target: &ExternalAttachTarget,
    title: &str,
) -> io::Result<Invocation> {
    if ![terminal, cli, runtime_dir, directory]
        .iter()
        .all(|path| safe_path(path))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Invalid external terminal path",
        ));
    }
    let args = target.arguments(runtime_dir);
    let (arguments, directory) = match emulator {
        Emulator::WindowsTerminal => {
            // wt.exe parses semicolons as command separators, even in some
            // quoted argument forms. Never feed it an ambiguous path.
            if [cli, runtime_dir, directory].iter().any(|path| {
                path.to_str()
                    .is_some_and(|value| value.contains(';') || value.contains('"'))
            }) {
                return Err(io::Error::new(
                    ErrorKind::InvalidInput,
                    "Windows Terminal path requires an alternate emulator",
                ));
            }
            let title: String = title
                .chars()
                .filter(|ch| !ch.is_control() && !matches!(ch, ';' | '"'))
                .take(120)
                .collect();
            let title = if title.trim().is_empty() {
                "Alera Terminal".into()
            } else {
                format!("Alera: {title}")
            };
            let mut command = vec![
                "new-tab".into(),
                "--title".into(),
                title.into(),
                "--startingDirectory".into(),
                directory.as_os_str().to_owned(),
                cli.as_os_str().to_owned(),
            ];
            command.extend(args);
            (command, None)
        }
        Emulator::GitBash => (
            vec![
                r"--command=usr\bin\bash.exe".into(),
                "--noprofile".into(),
                "--norc".into(),
                "-c".into(),
                posix_attach_command(cli, &args, directory, true)?.into(),
            ],
            None,
        ),
        Emulator::MacTerminal => (
            vec![
                "-e".into(),
                "on run argv".into(),
                "-e".into(),
                "tell application \"Terminal\" to do script (item 1 of argv)".into(),
                "-e".into(),
                "tell application \"Terminal\" to activate".into(),
                "-e".into(),
                "end run".into(),
                posix_attach_command(cli, &args, directory, false)?.into(),
            ],
            None,
        ),
        Emulator::LinuxTerminal => {
            let mut command = vec!["-e".into(), cli.as_os_str().to_owned()];
            command.extend(args);
            (command, Some(directory.to_owned()))
        }
    };
    Ok(Invocation {
        executable: terminal.to_owned(),
        arguments,
        directory,
    })
}

fn installed_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn available_emulators(git_bash: Option<&Path>) -> Vec<(Emulator, PathBuf)> {
    let mut result = Vec::new();
    if cfg!(windows) {
        let wt = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|dir| dir.join("Microsoft/WindowsApps/wt.exe"))
            .filter(|candidate| candidate.is_file())
            .or_else(|| installed_on_path("wt.exe"));
        if let Some(wt) = wt {
            result.push((Emulator::WindowsTerminal, wt));
        }
        // The user's own choice comes before the detected installations.
        if let Some(chosen) = git_bash.filter(|path| path.is_absolute() && path.is_file()) {
            result.push((Emulator::GitBash, chosen.to_owned()));
        }
        for (variable, suffix) in [
            ("ProgramFiles", "Git"),
            ("ProgramW6432", "Git"),
            ("ProgramFiles(x86)", "Git"),
            ("LOCALAPPDATA", "Programs/Git"),
        ] {
            if let Some(root) = std::env::var_os(variable).map(PathBuf::from) {
                let root = root.join(suffix);
                let candidate = root.join("git-bash.exe");
                if root.is_absolute()
                    && candidate.is_file()
                    && root.join("usr/bin/winpty.exe").is_file()
                    && !result.iter().any(|(_, path)| path == &candidate)
                {
                    result.push((Emulator::GitBash, candidate));
                }
            }
        }
        if let Some(candidate) = installed_on_path("git-bash.exe") {
            if candidate
                .parent()
                .is_some_and(|root| root.join("usr/bin/winpty.exe").is_file())
                && !result.iter().any(|(_, path)| path == &candidate)
            {
                result.push((Emulator::GitBash, candidate));
            }
        }
    } else if cfg!(target_os = "macos") {
        let executable = PathBuf::from("/usr/bin/osascript");
        if executable.is_file() {
            result.push((Emulator::MacTerminal, executable));
        }
    } else if cfg!(target_os = "linux") {
        if let Some(executable) = installed_on_path("x-terminal-emulator") {
            result.push((Emulator::LinuxTerminal, executable));
        }
    }
    result
}

// The selected terminal emulator must keep its interactive console visible.
#[allow(clippy::disallowed_methods)]
fn launch(invocation: &Invocation) -> io::Result<()> {
    let mut command = Command::new(&invocation.executable);
    command
        .args(&invocation.arguments)
        // Only the actual interactive emulator owns the console.
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_remove("ALERA_WORKSPACE_ID")
        .env_remove("ALERA_TAB_ID")
        .env_remove("ALERA_TERMINAL_SESSION_ID");
    if let Some(directory) = invocation.directory.as_ref() {
        command.current_dir(directory);
    } else if let Some(parent) = invocation.executable.parent() {
        command.current_dir(parent);
    }
    let mut child = command.spawn()?;
    // Windows Terminal can forward to another process and exit successfully.
    // Only an immediate failure permits a fallback. Success is a launch
    // acknowledgement, not proof that the interactive CLI has attached.
    let deadline = Instant::now() + Duration::from_millis(250);
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other("External emulator rejected launch"))
            };
        }
        if Instant::now() >= deadline {
            let _ = std::thread::Builder::new()
                .name("external-terminal-reap".into())
                .spawn(move || {
                    let _ = child.wait();
                });
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub(crate) fn open_verified_terminal(
    cli: &Path,
    runtime_dir: &Path,
    target: &ExternalAttachTarget,
    title: &str,
    git_bash: Option<&Path>,
) -> io::Result<&'static str> {
    let cli = dunce::canonicalize(cli)?;
    let runtime_dir = dunce::canonicalize(runtime_dir)?;
    let directory = if target.working_directory.is_absolute() && target.working_directory.is_dir() {
        dunce::canonicalize(&target.working_directory)?
    } else {
        cli.parent()
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "Alera CLI directory missing"))?
            .to_owned()
    };
    if !cli.is_file() || !runtime_dir.is_dir() {
        return Err(io::Error::new(
            ErrorKind::NotFound,
            "Existing CLI or Host runtime directory missing",
        ));
    }
    let mut error = io::Error::new(
        ErrorKind::NotFound,
        "No compatible external terminal emulator installed",
    );
    for (emulator, executable) in available_emulators(git_bash) {
        match build_invocation(
            emulator,
            &executable,
            &cli,
            &runtime_dir,
            &directory,
            target,
            title,
        )
        .and_then(|invocation| launch(&invocation))
        {
            Ok(()) => return Ok(emulator.label()),
            Err(failure) => error = failure,
        }
    }
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn target_value() -> serde_json::Value {
        json!({"handle":"pty-1","workspaceId":"ws-1","tabId":"tab-1",
            "ptyInstance":"2d40ec38-4a1c-4b74-ade0-8db70e4e3227:17",
            "workingDirectory":"project"})
    }

    fn target() -> ExternalAttachTarget {
        ExternalAttachTarget::parse(target_value(), "pty-1", "ws-1", "tab-1").unwrap()
    }

    #[test]
    fn readback_requires_all_owners_and_original_process() {
        let original = target_value();
        assert!(ExternalAttachTarget::parse(original.clone(), "pty-2", "ws-1", "tab-1").is_err());
        for (field, wrong) in [
            ("workspaceId", json!("other")),
            ("tabId", json!("other")),
            ("ptyInstance", json!("1")),
            ("workingDirectory", json!("path\nother")),
        ] {
            let mut bad = original.clone();
            bad[field] = wrong;
            assert!(ExternalAttachTarget::parse(bad, "pty-1", "ws-1", "tab-1").is_err());
        }
        let mut extra = original;
        extra["payload"] = json!({"private":"not expected"});
        assert!(ExternalAttachTarget::parse(extra, "pty-1", "ws-1", "tab-1").is_err());
    }

    #[test]
    fn windows_terminal_only_uses_verified_no_start_arguments() {
        let target = target();
        let cli = Path::new(r"C:\Program Files\Alera\alera.exe");
        let runtime = Path::new(r"C:\Users\User\Host Data");
        let cwd = Path::new(r"D:\專案\space directory");
        let plan = build_invocation(
            Emulator::WindowsTerminal,
            Path::new("wt.exe"),
            cli,
            runtime,
            cwd,
            &target,
            "Agent;\" close",
        )
        .unwrap();
        assert_eq!(plan.arguments[0], "new-tab");
        assert_eq!(plan.arguments[2], "Alera: Agent close");
        assert_eq!(plan.arguments[4], cwd.as_os_str());
        assert_eq!(plan.arguments[5], cli.as_os_str());
        assert_eq!(&plan.arguments[6..], target.arguments(runtime));
        assert!(plan.arguments.contains(&OsString::from("--no-start")));
        assert!(plan.arguments.contains(&OsString::from("attach-verified")));
        assert!(build_invocation(
            Emulator::WindowsTerminal,
            Path::new("wt.exe"),
            cli,
            runtime,
            Path::new(r"D:\one;two"),
            &target,
            "Agent"
        )
        .is_err());
    }

    #[test]
    fn mac_and_git_bash_quote_paths_without_using_the_agent_title() {
        let target = target();
        let mac = build_invocation(
            Emulator::MacTerminal,
            Path::new("/usr/bin/osascript"),
            Path::new("/Users/O'Neil/Alera cli"),
            Path::new("/tmp/Host Data"),
            Path::new("/Users/O'Neil/work;$(bad)"),
            &target,
            "$(do not run)",
        )
        .unwrap();
        let command = mac.arguments.last().unwrap().to_str().unwrap();
        assert!(command.starts_with(
            "cd '/Users/O'\"'\"'Neil/work;$(bad)' && exec '/Users/O'\"'\"'Neil/Alera cli'"
        ));
        assert!(!command.contains("do not run"));
        let bash = build_invocation(
            Emulator::GitBash,
            Path::new("git-bash.exe"),
            Path::new(r"C:\O'Neil\Alera\alera.exe"),
            Path::new(r"C:\Host Data"),
            Path::new(r"D:\work;folder"),
            &target,
            "ignored",
        )
        .unwrap();
        let command = bash.arguments.last().unwrap().to_str().unwrap();
        assert!(command.starts_with("cd 'D:/work;folder' && exec env MSYS2_ARG_CONV_EXCL='*' /usr/bin/winpty.exe 'C:/O'\"'\"'Neil/Alera/alera.exe'"));
        assert!(command.contains("'C:\\Host Data'"));
        assert!(command.contains("'--no-start' '"));
        assert!(command.contains("'--expected-tab-id=tab-1'"));
        assert!(!command.contains("ignored"));
    }

    #[test]
    fn linux_emulator_uses_direct_arguments_and_working_directory() {
        let target = target();
        let cli = Path::new("/opt/Alera CLI/alera");
        let cwd = Path::new("/home/user/project");
        let runtime = Path::new("/tmp/host data");
        let plan = build_invocation(
            Emulator::LinuxTerminal,
            Path::new("/usr/bin/x-terminal-emulator"),
            cli,
            runtime,
            cwd,
            &target,
            "ignored",
        )
        .unwrap();
        assert_eq!(plan.arguments[0], "-e");
        assert_eq!(plan.arguments[1], cli.as_os_str());
        assert_eq!(&plan.arguments[2..], target.arguments(runtime));
        assert_eq!(plan.directory.as_deref(), Some(cwd));
    }
}
