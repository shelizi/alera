//! Where a command named without a path may be found on Windows.
//!
//! A project folder is not trusted: a `gh.cmd` or `claude.cmd` in it must never
//! run because Alera asked for `gh` or `claude`. Only absolute folders of PATH
//! and of the package managers of the user are searched, and `cmd.exe` is told
//! to skip the current directory too, for the names that scripts use.

use std::path::PathBuf;

/// `cmd.exe` and `CreateProcess` skip the current directory while this is set.
pub const NO_CURRENT_DIRECTORY: &str = "NoDefaultCurrentDirectoryInExePath";

/// Every child inherits it. Call it first in `main`, before there are threads.
pub fn protect_this_process() {
    if cfg!(windows) {
        std::env::set_var(NO_CURRENT_DIRECTORY, "1");
    }
}

/// For a child whose environment was cleared or replaced.
pub fn protect_command(command: &mut std::process::Command) {
    if cfg!(windows) {
        command.env(NO_CURRENT_DIRECTORY, "1");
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
    use std::path::Path;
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
    let extensions = if Path::new(executable).extension().is_some() {
        vec![String::new()]
    } else {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string())
            .split(';')
            .filter(|extension| !extension.is_empty())
            .map(str::to_string)
            .collect()
    };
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
    use std::path::Path;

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
}
