//! Device-local Windows shell selection for explicitly requested desktop
//! terminals. Never search the repository/current directory, invoke a shim,
//! or interpret the configured path as a command line.
use std::{
    io,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsTerminalShell {
    pub executable: PathBuf,
    pub arguments: Vec<String>,
}

fn local_absolute(path: &Path) -> bool {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn valid_pwsh_shape(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 1024
        && !value.chars().any(char::is_control)
        && local_absolute(Path::new(value))
        && Path::new(value)
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("pwsh.exe"))
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "PowerShell 7 must be an installed, absolute local pwsh.exe outside the workspace",
    )
}

fn checked_executable(path: &Path, name: &str, root: &Path) -> Option<PathBuf> {
    if !local_absolute(path) || path.starts_with(root) {
        return None;
    }
    let path = dunce::canonicalize(path).ok()?;
    if !local_absolute(&path)
        || path.starts_with(root)
        || !path.is_file()
        || !path
            .file_name()
            .and_then(|part| part.to_str())
            .is_some_and(|part| part.eq_ignore_ascii_case(name))
    {
        return None;
    }
    Some(path)
}

pub fn checked_pwsh(value: &str, workspace: &Path) -> io::Result<PathBuf> {
    if !valid_pwsh_shape(value) {
        return Err(invalid());
    }
    let root = dunce::canonicalize(workspace)?;
    checked_executable(Path::new(value), "pwsh.exe", &root).ok_or_else(invalid)
}

fn select_from(
    configured: Option<&str>,
    workspace: &Path,
    candidates: impl IntoIterator<Item = PathBuf>,
    system_root: Option<&Path>,
) -> io::Result<WindowsTerminalShell> {
    let root = dunce::canonicalize(workspace)?;
    if let Some(value) = configured {
        return Ok(WindowsTerminalShell {
            executable: checked_pwsh(value, &root)?,
            arguments: vec![],
        });
    }
    for path in candidates.into_iter().take(192) {
        if let Some(executable) = checked_executable(&path, "pwsh.exe", &root) {
            return Ok(WindowsTerminalShell {
                executable,
                arguments: vec![],
            });
        }
    }
    if let Some(system) = system_root.filter(|path| local_absolute(path)) {
        if let Some(executable) = checked_executable(
            &system.join("System32/WindowsPowerShell/v1.0/powershell.exe"),
            "powershell.exe",
            &root,
        ) {
            return Ok(WindowsTerminalShell {
                executable,
                arguments: vec![],
            });
        }
        if let Some(executable) =
            checked_executable(&system.join("System32/cmd.exe"), "cmd.exe", &root)
        {
            return Ok(WindowsTerminalShell {
                executable,
                arguments: vec!["/d".into()],
            });
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "No installed Windows interactive shell found",
    ))
}

/// Private, Host-owned tab recovery state; never accepted from a projected
/// client Tab or exposed as a portable setting.
pub const DESKTOP_WINDOWS_SHELL_KEY: &str = "desktopWindowsShellV1";

/// Reopen the *same* shell selected when this terminal was created. Do not
/// honor a new PATH order, silently switch to cmd, or accept persisted argv.
/// Only explicit pwsh or the exact installed Windows system fallback is
/// valid. Missing or redirected executables fail before the old PTY is stopped.
pub fn restore_windows_terminal_shell(
    executable: &str,
    workspace: &Path,
) -> io::Result<WindowsTerminalShell> {
    if !cfg!(windows) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Saved Windows shell is Windows-only",
        ));
    }
    let system = local_env("SystemRoot").or_else(|| local_env("WINDIR"));
    restore_from(executable, workspace, system.as_deref())
}

fn restore_from(
    executable: &str,
    workspace: &Path,
    system_root: Option<&Path>,
) -> io::Result<WindowsTerminalShell> {
    let fail = || {
        io::Error::new(io::ErrorKind::InvalidInput,"Saved terminal shell is unavailable or changed; create a new terminal with the current setting")
    };
    if executable.is_empty()
        || executable.len() > 1024
        || executable.chars().any(char::is_control)
        || !local_absolute(Path::new(executable))
    {
        return Err(fail());
    }
    let root = dunce::canonicalize(workspace)?;
    let exact = Path::new(executable);
    let name = exact
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(fail)?;
    if name.eq_ignore_ascii_case("pwsh.exe") {
        let checked = checked_pwsh(executable, &root)?;
        if checked != exact {
            return Err(fail());
        }
        return Ok(WindowsTerminalShell {
            executable: checked,
            arguments: vec![],
        });
    }
    let system = system_root
        .filter(|path| local_absolute(path))
        .ok_or_else(fail)?;
    for (name, relative, args) in [
        (
            "powershell.exe",
            "System32/WindowsPowerShell/v1.0/powershell.exe",
            vec![],
        ),
        ("cmd.exe", "System32/cmd.exe", vec!["/d".into()]),
    ] {
        if let Some(checked) = checked_executable(&system.join(relative), name, &root) {
            if checked == exact {
                return Ok(WindowsTerminalShell {
                    executable: checked,
                    arguments: args,
                });
            }
        }
    }
    Err(fail())
}

fn local_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| local_absolute(path))
}

fn installed_pwsh_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for name in ["ProgramFiles", "ProgramW6432"] {
        if let Some(dir) = local_env(name) {
            candidates.push(dir.join("PowerShell/7/pwsh.exe"));
        }
    }
    if let Some(dir) = local_env("SCOOP") {
        candidates.push(dir.join("apps/pwsh/current/pwsh.exe"));
    }
    if let Some(dir) = local_env("USERPROFILE") {
        candidates.push(dir.join("scoop/apps/pwsh/current/pwsh.exe"));
    }
    if let Some(dir) = local_env("LOCALAPPDATA") {
        candidates.push(dir.join("Programs/PowerShell/7/pwsh.exe"));
        candidates.push(dir.join("Microsoft/WindowsApps/pwsh.exe"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(
            std::env::split_paths(&path)
                .filter(|dir| local_absolute(dir))
                .take(180)
                .map(|dir| dir.join("pwsh.exe")),
        );
    }
    candidates
}

/// A blank setting means installed pwsh -> Windows PowerShell -> cmd.
/// A missing explicit override fails rather than silently choosing another
/// shell. Called from a background desktop action and revalidated by Host.
pub fn resolve_windows_terminal_shell(
    configured: Option<&str>,
    workspace: &Path,
) -> io::Result<WindowsTerminalShell> {
    if !cfg!(windows) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "PowerShell 7 override is Windows-only",
        ));
    }
    let system = local_env("SystemRoot").or_else(|| local_env("WINDIR"));
    select_from(
        configured,
        workspace,
        installed_pwsh_candidates(),
        system.as_deref(),
    )
}

/// PowerShell for one cross-host launch. pwsh, then Windows PowerShell.
/// Never cmd, and never the user's terminal preference.
pub fn resolve_peer_powershell(workspace: &Path) -> io::Result<WindowsTerminalShell> {
    if !cfg!(windows) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Peer PowerShell is Windows-only",
        ));
    }
    let system = local_env("SystemRoot").or_else(|| local_env("WINDIR"));
    let mut shell = select_powershell(workspace, installed_pwsh_candidates(), system.as_deref())?;
    // cmd /d skips AutoRun. -NoProfile is the same idea: a profile must not
    // read the typed task before PowerShell parses it.
    shell.arguments = vec!["-NoLogo".into(), "-NoProfile".into()];
    Ok(shell)
}

fn select_powershell(
    workspace: &Path,
    candidates: impl IntoIterator<Item = PathBuf>,
    system_root: Option<&Path>,
) -> io::Result<WindowsTerminalShell> {
    let root = dunce::canonicalize(workspace)?;
    for path in candidates.into_iter().take(192) {
        if let Some(executable) = nonempty(checked_executable(&path, "pwsh.exe", &root)) {
            return Ok(WindowsTerminalShell {
                executable,
                arguments: vec![],
            });
        }
    }
    if let Some(system) = system_root.filter(|path| local_absolute(path)) {
        let powershell = system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
        if let Some(executable) = nonempty(checked_executable(&powershell, "powershell.exe", &root))
        {
            return Ok(WindowsTerminalShell {
                executable,
                arguments: vec![],
            });
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "PowerShell is not installed",
    ))
}

/// App execution aliases are empty files. Launching one opens the Store.
fn nonempty(path: Option<PathBuf>) -> Option<PathBuf> {
    path.filter(|path| {
        std::fs::metadata(path)
            .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(path: &Path) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"fixture: never executed").unwrap();
        dunce::canonicalize(path).unwrap()
    }
    #[test]
    fn windows_terminal_shell_override_and_fallback_order() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let workspace = root.join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let first = file(&root.join("Program Files/PowerShell/7/pwsh.exe"));
        let second = file(&root.join("scoop/apps/pwsh/current/pwsh.exe"));
        let rogue = file(&workspace.join("pwsh.exe"));
        let system = root.join("Windows");
        let ps5 = file(&system.join("System32/WindowsPowerShell/v1.0/powershell.exe"));
        let cmd = file(&system.join("System32/cmd.exe"));
        assert_eq!(
            select_from(
                None,
                &workspace,
                [rogue.clone(), first.clone(), second.clone()],
                Some(&system)
            )
            .unwrap()
            .executable,
            first
        );
        assert_eq!(
            select_from(
                Some(second.to_str().unwrap()),
                &workspace,
                [first],
                Some(&system)
            )
            .unwrap()
            .executable,
            second
        );
        assert!(select_from(Some(rogue.to_str().unwrap()), &workspace, [], Some(&system)).is_err());
        assert!(select_from(Some("pwsh.exe"), &workspace, [], Some(&system)).is_err());
        let fallback = select_from(None, &workspace, [], Some(&system)).unwrap();
        assert_eq!(fallback.executable, ps5);
        assert!(fallback.arguments.is_empty());
        std::fs::remove_file(ps5).unwrap();
        let fallback = select_from(None, &workspace, [], Some(&system)).unwrap();
        assert_eq!(fallback.executable, cmd);
        assert_eq!(fallback.arguments, ["/d"]);
        assert!(!valid_pwsh_shape("pwsh.exe -Command calc"));
        assert!(!valid_pwsh_shape(&root.join("pwsh.cmd").to_string_lossy()));
    }
    #[test]
    fn peer_dispatch_powershell_prefers_pwsh_and_never_returns_cmd() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let workspace = root.join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let system = root.join("Windows");
        let ps5 = file(&system.join("System32/WindowsPowerShell/v1.0/powershell.exe"));
        let cmd = file(&system.join("System32/cmd.exe"));
        let pwsh = file(&root.join("PowerShell/7/pwsh.exe"));
        let inside = file(&workspace.join("pwsh.exe"));
        let empty = root.join("empty/pwsh.exe");
        std::fs::create_dir_all(empty.parent().unwrap()).unwrap();
        std::fs::write(&empty, b"").unwrap();
        let chosen = select_powershell(&workspace, [inside, empty, pwsh.clone()], Some(&system))
            .unwrap();
        assert_eq!(chosen.executable, pwsh);
        let only_windows = select_powershell(&workspace, [], Some(&system)).unwrap();
        assert_eq!(only_windows.executable, ps5);
        std::fs::remove_file(&ps5).unwrap();
        assert!(select_powershell(&workspace, [], Some(&system)).is_err());
        let _ = cmd;
    }
    #[test]
    fn saved_shell_restoration_is_exact_and_never_uses_a_new_fallback() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let workspace = root.join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let system = root.join("Windows");
        let cmd = file(&system.join("System32/cmd.exe"));
        let ps5 = file(&system.join("System32/WindowsPowerShell/v1.0/powershell.exe"));
        let pwsh = file(&root.join("tools/pwsh.exe"));
        let fake_cmd = file(&root.join("tools/cmd.exe"));
        let saved = restore_from(cmd.to_str().unwrap(), &workspace, Some(&system)).unwrap();
        assert_eq!(saved.executable, cmd);
        assert_eq!(saved.arguments, ["/d"]);
        assert_eq!(
            restore_from(ps5.to_str().unwrap(), &workspace, Some(&system))
                .unwrap()
                .executable,
            ps5
        );
        assert_eq!(
            restore_from(pwsh.to_str().unwrap(), &workspace, Some(&system))
                .unwrap()
                .executable,
            pwsh
        );
        assert!(restore_from(fake_cmd.to_str().unwrap(), &workspace, Some(&system)).is_err());
        std::fs::remove_file(&pwsh).unwrap();
        assert!(restore_from(pwsh.to_str().unwrap(), &workspace, Some(&system)).is_err());
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "requires actual installed PowerShell 7"]
    fn windows_terminal_shell_installed_pwsh_runs_direct_version_probe() {
        let dir = tempfile::tempdir().unwrap();
        let value = std::env::var("ALERA_TEST_PWSH").unwrap();
        let launch = resolve_windows_terminal_shell(Some(&value), dir.path()).unwrap();
        let output = crate::child_process::windowless_command(&launch.executable)
            .arg("--version")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("PowerShell 7."));
        println!(
            "PWSH_VERSION_PASS {}",
            String::from_utf8_lossy(&output.stdout).trim()
        );
    }
}
