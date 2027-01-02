//! Where a command named without a path may be found on Windows.
//!
//! A project folder is not trusted: a `gh.cmd` or `claude.cmd` in it must never
//! run because Alera asked for `gh` or `claude`. Only absolute folders of PATH
//! and of the package managers of the user are searched, and `cmd.exe` is told
//! to skip the current directory too, for the names that scripts use.

#[cfg(any(windows, test))]
use std::path::{Path, PathBuf};

/// `cmd.exe` and `CreateProcess` skip the current directory while this is set.
/// Only the background commands of Alera get it: a batch file of a project that
/// calls another one of its folder needs the current directory.
pub const NO_CURRENT_DIRECTORY: &str = "NoDefaultCurrentDirectoryInExePath";
/// Set beside it when the variable was not there before, so that a process of
/// Alera knows that it is not a setting of the user.
pub const ADDED_BY_ALERA: &str = "ALERA_ADDED_NO_CURRENT_DIRECTORY";

/// In the environment a caller passes for a command: it is one of the user.
/// Never reaches the child.
pub const USER_COMMAND: &str = "ALERA_USER_COMMAND";

/// For a command that Alera runs on its own. Also after `env_clear`.
pub fn protect_command(command: &mut std::process::Command) {
    if !cfg!(windows) {
        return;
    }
    match std::env::var_os(NO_CURRENT_DIRECTORY) {
        Some(value) => {
            command.env(NO_CURRENT_DIRECTORY, value);
        }
        None => {
            command.env(NO_CURRENT_DIRECTORY, "1");
            command.env(ADDED_BY_ALERA, "1");
        }
    }
}

/// For what the user, an Agent or a script of the project runs: takes back what
/// [`protect_command`] added, and keeps a value the user has.
pub fn for_user_command(command: &mut std::process::Command) {
    if !cfg!(windows) {
        return;
    }
    match std::env::var_os(NO_CURRENT_DIRECTORY) {
        Some(value) => command.env(NO_CURRENT_DIRECTORY, value),
        None => command.env_remove(NO_CURRENT_DIRECTORY),
    };
    command.env_remove(ADDED_BY_ALERA);
}

/// A process of Alera that another one started in the background drops what
/// was added for it. Call it first in `main`, before there are threads.
pub fn forget_inherited_protection() {
    if cfg!(windows) && std::env::var_os(ADDED_BY_ALERA).is_some() {
        std::env::remove_var(NO_CURRENT_DIRECTORY);
        std::env::remove_var(ADDED_BY_ALERA);
    }
}

/// The system folder as Windows knows it, which no variable can move.
#[cfg(windows)]
fn system_folder() -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = [0u16; 260];
    // SAFETY: the buffer is writable for the length that is passed with it.
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return PathBuf::from(r"C:\Windows\System32");
    }
    std::ffi::OsString::from_wide(&buffer[..length]).into()
}

/// `cmd.exe` by its full path.
pub fn system_command_shell() -> String {
    #[cfg(windows)]
    return system_folder()
        .join("cmd.exe")
        .to_string_lossy()
        .into_owned();
    #[cfg(not(windows))]
    return "cmd.exe".to_string();
}

/// Commands that `cmd.exe` runs itself, so no file is looked for.
#[cfg(windows)]
const BUILT_IN: &[&str] = &[
    "assoc", "break", "call", "cd", "chdir", "cls", "color", "copy", "date", "del", "dir", "echo",
    "endlocal", "erase", "exit", "for", "ftype", "goto", "if", "md", "mkdir", "mklink", "move",
    "path", "pause", "popd", "prompt", "pushd", "rd", "rem", "ren", "rename", "rmdir", "set",
    "setlocal", "shift", "start", "time", "title", "type", "ver", "verify", "vol",
];

/// The folders of `path` that mean the same from every current directory.
#[cfg(any(windows, test))]
fn trusted_folders(path: &std::ffi::OsStr) -> impl Iterator<Item = PathBuf> + '_ {
    std::env::split_paths(path).filter(|folder| folder.is_absolute())
}

/// What may follow `name`. A name with a dot is tried as it is first, and then
/// like any other, because the dot of `python3.11` starts no extension. A name
/// without one is never taken as it is: npm puts a shell script without an
/// extension beside its `.cmd`.
#[cfg(any(windows, test))]
fn extensions_for(name: &str, pathext: &str) -> Vec<String> {
    let as_written = Path::new(name).extension().map(|_| String::new());
    let listed = pathext
        .split(';')
        .filter(|extension| !extension.is_empty())
        .map(str::to_string);
    as_written.into_iter().chain(listed).collect()
}

/// The first file of `name` in the absolute `folders`.
#[cfg(any(windows, test))]
fn found_in(
    folders: impl IntoIterator<Item = PathBuf>,
    name: &str,
    extensions: &[String],
) -> Option<PathBuf> {
    folders
        .into_iter()
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| {
            extensions
                .iter()
                .map(move |extension| folder.join(format!("{name}{extension}")))
        })
        .find(|candidate| candidate.is_file())
}

/// Resolves a command with `PATHEXT` against PATH and the usual folders of the
/// user's tools, never against a working directory. A name with a path stays as
/// it was written. A name that is nowhere becomes a file of the system folder
/// that does not exist, so that no shell goes looking for it.
#[cfg(windows)]
pub fn resolve_windows_executable(executable: &str, environment_path: Option<&str>) -> String {
    if executable.contains(['/', '\\']) {
        return executable.to_string();
    }
    let lower = executable.to_ascii_lowercase();
    if lower == "cmd" || lower == "cmd.exe" {
        return system_command_shell();
    }
    if BUILT_IN.contains(&lower.as_str()) {
        return executable.to_string();
    }
    let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
    let extensions = extensions_for(executable, &pathext);
    let path = environment_path
        .map(std::ffi::OsString::from)
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let mut folders: Vec<PathBuf> = trusted_folders(&path).collect();
    // Tools installed mid-session, before PATH reaches this process.
    let user_folders: [(&str, &[&str]); 3] = [
        (
            "USERPROFILE",
            &[r"scoop\shims", r".cargo\bin", r".local\bin"],
        ),
        ("APPDATA", &["npm"]),
        ("LOCALAPPDATA", &["pnpm"]),
    ];
    for (variable, below) in user_folders {
        if let Some(base) = std::env::var_os(variable) {
            let base = PathBuf::from(base);
            folders.extend(below.iter().map(|folder| base.join(folder)));
        }
    }
    folders.push(system_folder());
    found_in(folders, executable, &extensions)
        .unwrap_or_else(|| system_folder().join(format!("alera-not-found-{executable}")))
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_absolute_folders_of_path_are_searched() {
        let first = tempfile::tempdir().unwrap();
        let path = std::env::join_paths([
            Path::new(""),
            Path::new("."),
            Path::new("tools"),
            first.path(),
        ])
        .unwrap();
        assert_eq!(
            trusted_folders(&path).collect::<Vec<_>>(),
            vec![first.path().to_path_buf()]
        );
        std::fs::write(first.path().join("gh.cmd"), "").unwrap();
        let extensions = vec![".cmd".to_string()];
        assert_eq!(
            found_in([first.path().to_path_buf()], "gh", &extensions),
            Some(first.path().join("gh.cmd"))
        );
        assert_eq!(
            found_in([PathBuf::from(".")], "Cargo", &[".toml".into()]),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_command_of_the_working_directory_is_not_found() {
        // The test runs in the folder of the crate, which has this file.
        let missing = resolve_windows_executable("Cargo.toml", Some(r".;;"));
        assert!(Path::new(&missing).is_absolute() && !Path::new(&missing).exists());
        assert!(missing.ends_with("alera-not-found-Cargo.toml"));
        assert_eq!(
            resolve_windows_executable(r".\build.cmd", None),
            r".\build.cmd"
        );
        assert_eq!(resolve_windows_executable("echo", None), "echo");
        assert!(Path::new(&resolve_windows_executable("cmd.exe", None)).is_absolute());
    }

    // The extensions of `PATHEXT` are upper case and the file is not.
    #[cfg(windows)]
    #[test]
    fn a_dotted_name_is_also_completed() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("python3.11.exe"), "").unwrap();
        let extensions = extensions_for("python3.11", ".EXE;.CMD");
        assert_eq!(extensions, ["", ".EXE", ".CMD"]);
        let found = found_in([folder.path().to_path_buf()], "python3.11", &extensions).unwrap();
        assert!(found
            .to_string_lossy()
            .to_lowercase()
            .ends_with("python3.11.exe"));
        assert_eq!(extensions_for("claude", ".CMD"), [".CMD"]);
    }

    #[test]
    fn a_dotted_name_takes_an_extension_of_the_list() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("python3.11.exe"), "").unwrap();
        let extensions = extensions_for("python3.11", ".exe;;.cmd");
        assert_eq!(extensions, ["", ".exe", ".cmd"]);
        assert_eq!(
            found_in([folder.path().to_path_buf()], "python3.11", &extensions),
            Some(folder.path().join("python3.11.exe"))
        );
        assert_eq!(extensions_for("claude", ".cmd"), [".cmd"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_batch_file_of_the_user_still_calls_its_neighbour() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("first.bat"), "@call second.bat\r\n").unwrap();
        std::fs::write(folder.path().join("second.bat"), "@exit /b 7\r\n").unwrap();
        let mut command = crate::child_process::windowless_command(system_command_shell());
        command
            .args(["/d", "/c", "call first.bat"])
            .current_dir(folder.path());
        assert!(command
            .get_envs()
            .any(|(key, value)| key == NO_CURRENT_DIRECTORY && value.is_some()));
        for_user_command(&mut command);
        assert_eq!(command.status().unwrap().code(), Some(7));
    }
}
