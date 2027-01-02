//! The command line and shell invocation Alera hands to the platform shell.
//!
//! On Windows, Win32 `CreateProcess` only resolves `.exe` files and cannot
//! launch `.cmd`/`.bat` scripts or shims (such as those installed by Scoop,
//! npm, pnpm, and nvm) without invoking `cmd.exe`. Quoting rules mirror Dart's
//! `_getShellArguments` so calls across Rust and Flutter remain consistent.

/// How a command reaches its shell. Windows needs a raw command line because
/// `cmd.exe` does not read the backslash escaping `std::process::Command`
/// applies to ordinary arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellInvocation {
    Posix {
        program: String,
        arguments: Vec<String>,
    },
    Windows {
        program: String,
        raw_arguments: String,
    },
}

pub fn shell_invocation(executable: &str, arguments: &[String]) -> ShellInvocation {
    if cfg!(windows) {
        windows_shell_invocation(executable, arguments)
    } else {
        posix_shell_invocation(executable, arguments)
    }
}

pub fn posix_shell_invocation(executable: &str, arguments: &[String]) -> ShellInvocation {
    let mut line = single_quoted(executable);
    for argument in arguments {
        line.push(' ');
        line.push_str(&single_quoted(argument));
    }
    ShellInvocation::Posix {
        program: "/bin/sh".to_string(),
        arguments: vec!["-c".to_string(), line],
    }
}

/// `/d` skips AutoRun scripts, and `/s` makes `cmd.exe` strip the outer quotes
/// of the `/c` argument and take everything between them verbatim. That is what
/// lets each token carry its own quotes.
///
/// `cmd.exe` does not read `\"`, so an argument is quoted the way `cmd.exe`
/// counts quotes, or its text could run as a command. Only a call of `cmd.exe`
/// itself hands it a command line on purpose and keeps the old quoting.
pub fn windows_shell_invocation(executable: &str, arguments: &[String]) -> ShellInvocation {
    let commands = is_command_shell(executable);
    let delayed = arguments.iter().any(|argument| argument.contains('!'));
    let mut line = String::from(if delayed && !commands {
        "/d /v:off /s /c \""
    } else {
        "/d /s /c \""
    });
    line.push_str(&double_quoted(executable));
    for argument in arguments {
        line.push(' ');
        if commands {
            line.push_str(&double_quoted(argument));
        } else {
            line.push_str(&quote_cmd_prompt_argument(argument));
        }
    }
    line.push('"');
    ShellInvocation::Windows {
        program: crate::executable_search::system_command_shell(),
        raw_arguments: line,
    }
}

#[cfg(windows)]
pub use crate::executable_search::resolve_windows_executable;

fn is_command_shell(executable: &str) -> bool {
    let name = executable.rsplit(['/', '\\']).next().unwrap_or(executable);
    name.eq_ignore_ascii_case("cmd") || name.eq_ignore_ascii_case("cmd.exe")
}

// A resolved native executable is started without cmd.exe, which would read its
// arguments as commands and expand percent-delimited tokens. A hidden shell
// does not guarantee a hidden console grandchild either. The shell stays for
// .cmd/.bat shims, unresolved commands and cmd.exe itself.
#[cfg(windows)]
fn starts_without_shell(executable: &str) -> bool {
    let path = std::path::Path::new(executable);
    !is_command_shell(executable)
        && path.is_absolute()
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                extension.eq_ignore_ascii_case("exe") || extension.eq_ignore_ascii_case("com")
            })
}

/// A batch line that hands its arguments to something that reads them again:
/// PowerShell does not keep `""`, and CALL expands `%` a second time.
#[cfg(windows)]
fn reads_arguments_again(batch: &str) -> bool {
    let lower = batch.to_ascii_lowercase();
    if !(lower.ends_with(".cmd") || lower.ends_with(".bat")) {
        return false;
    }
    std::fs::read(batch).is_ok_and(|bytes| {
        String::from_utf8_lossy(&bytes).lines().any(|line| {
            let line = line.to_ascii_lowercase();
            (line.contains("%*") || line.contains("%1"))
                && (line.contains("powershell")
                    || line.contains("pwsh")
                    || line.split_whitespace().any(|word| word == "call"))
        })
    })
}

#[cfg(windows)]
fn batch_argument_problem(resolved: &str, arguments: &[String]) -> Option<&'static str> {
    if starts_without_shell(resolved) || is_command_shell(resolved) {
        return None;
    }
    let any = |characters: &[char]| arguments.iter().any(|value| value.contains(characters));
    if any(&['\r', '\n', '\0']) {
        Some("A batch file cannot receive text with line breaks.")
    } else if any(&['"', '%']) && reads_arguments_again(resolved) {
        Some("This batch file hands its arguments on in a way that cannot keep quotes or percent signs.")
    } else {
        None
    }
}

/// Why `arguments` cannot reach `executable` unchanged through the shell of
/// this system. A caller that holds the text can send it another way.
pub fn unsafe_shell_argument(
    executable: &str,
    arguments: &[String],
    environment_path: Option<&str>,
) -> Option<&'static str> {
    #[cfg(windows)]
    {
        let resolved = resolve_windows_executable(executable, environment_path);
        if let Some(problem) = batch_argument_problem(&resolved, arguments) {
            return Some(problem);
        }
        // cmd.exe takes a little over 8000 characters on one line.
        let length: usize = arguments.iter().map(|value| value.chars().count()).sum();
        (!starts_without_shell(&resolved) && length > 8000)
            .then_some("The text is too long for cmd.exe.")
    }
    #[cfg(not(windows))]
    {
        let _ = (executable, arguments, environment_path);
        None
    }
}

/// A program that does not exist, so that a command that cannot be passed on
/// safely fails to start.
#[cfg(windows)]
fn refused_program() -> std::path::PathBuf {
    std::path::Path::new(&crate::executable_search::system_command_shell())
        .with_file_name("alera-refused-batch-argument")
}

/// Builds a windowless asynchronous command, using the shell when needed.
/// `_working_directory` is never searched for the executable.
#[cfg(feature = "async-process")]
pub fn windowless_async_shell_command(
    executable: &str,
    arguments: &[String],
    _working_directory: Option<&str>,
    environment_path: Option<&str>,
) -> tokio::process::Command {
    #[cfg(windows)]
    let resolved = resolve_windows_executable(executable, environment_path);
    #[cfg(not(windows))]
    let resolved = {
        let _ = environment_path;
        executable.to_string()
    };

    #[cfg(windows)]
    {
        if batch_argument_problem(&resolved, arguments).is_some() {
            return crate::child_process::windowless_async_command(refused_program());
        }
        if starts_without_shell(&resolved) {
            let mut command = crate::child_process::windowless_async_command(&resolved);
            command.args(arguments);
            return command;
        }
    }

    match shell_invocation(&resolved, arguments) {
        ShellInvocation::Posix { program, arguments } => {
            let mut command = crate::child_process::windowless_async_command(program);
            command.args(arguments);
            command
        }
        ShellInvocation::Windows {
            program,
            raw_arguments,
        } => {
            #[cfg_attr(not(windows), allow(unused_mut))]
            let mut command = crate::child_process::windowless_async_command(program);
            #[cfg(windows)]
            {
                command.raw_arg(&raw_arguments);
            }
            #[cfg(not(windows))]
            {
                let _ = raw_arguments;
            }
            command
        }
    }
}

/// Builds a windowless synchronous command, using the shell when needed.
pub fn windowless_shell_command(
    executable: &str,
    arguments: &[String],
    _working_directory: Option<&str>,
    environment_path: Option<&str>,
) -> std::process::Command {
    #[cfg(windows)]
    let resolved = resolve_windows_executable(executable, environment_path);
    #[cfg(not(windows))]
    let resolved = {
        let _ = environment_path;
        executable.to_string()
    };

    #[cfg(windows)]
    {
        if batch_argument_problem(&resolved, arguments).is_some() {
            return crate::child_process::windowless_command(refused_program());
        }
        if starts_without_shell(&resolved) {
            let mut command = crate::child_process::windowless_command(&resolved);
            command.args(arguments);
            return command;
        }
    }

    match shell_invocation(&resolved, arguments) {
        ShellInvocation::Posix { program, arguments } => {
            let mut command = crate::child_process::windowless_command(program);
            command.args(arguments);
            command
        }
        ShellInvocation::Windows {
            program,
            raw_arguments,
        } => {
            #[cfg_attr(not(windows), allow(unused_mut))]
            let mut command = crate::child_process::windowless_command(program);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                command.raw_arg(&raw_arguments);
            }
            #[cfg(not(windows))]
            {
                let _ = raw_arguments;
            }
            command
        }
    }
}

/// The text of a PowerShell single-quoted string, without the quotes around it.
///
/// PowerShell also ends such a string at U+2018, U+2019, U+201A and U+201B.
/// Each of them, doubled like `'`, stands for itself, so nothing is changed.
pub fn powershell_single_quote_escaped(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if matches!(character, '\'' | '\u{2018}'..='\u{201B}') {
            escaped.push(character);
        }
        escaped.push(character);
    }
    escaped
}

/// `value` as one PowerShell argument, taken literally.
pub fn powershell_single_quoted(value: &str) -> String {
    format!("'{}'", powershell_single_quote_escaped(value))
}

/// One argument of a line typed at the cmd prompt.
///
/// cmd expands `%VAR%` even inside double quotes, and the expanded text can
/// close the quotes and run as a command. Each `%` is therefore written as
/// `^%` outside the quotes. Backslashes before any quote are doubled, or the
/// program reads that quote as text.
pub fn quote_cmd_prompt_argument(value: &str) -> String {
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    let mut characters = value.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\\' => {
                backslashes += 1;
                quoted.push(character);
                continue;
            }
            '"' => {
                quoted.extend(std::iter::repeat_n('\\', backslashes));
                quoted.push_str("\"\"");
            }
            '%' => {
                quoted.extend(std::iter::repeat_n('\\', backslashes));
                quoted.push_str("\"^%");
                while characters.next_if_eq(&'%').is_some() {
                    quoted.push_str("^%");
                }
                quoted.push('"');
            }
            _ => quoted.push(character),
        }
        backslashes = 0;
    }
    quoted.extend(std::iter::repeat_n('\\', backslashes));
    quoted.push('"');
    quoted
}

fn single_quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn double_quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\\\""))
}

#[cfg(all(test, windows))]
mod windows_version_probe_tests {
    use super::*;

    #[test]
    fn native_version_probe_preserves_exact_path_and_bypasses_cmd() {
        let executable = r"C:\Program Files\%ALERA_PROBE%\agy.EXE";
        let arguments = vec!["--version".to_owned()];
        let command = windowless_shell_command(executable, &arguments, None, None);
        assert_eq!(command.get_program(), std::ffi::OsStr::new(executable));
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            vec![std::ffi::OsStr::new("--version")]
        );
    }

    #[test]
    fn version_probe_keeps_batch_wrappers_and_other_calls_in_shell() {
        let version = vec!["--version".to_owned()];
        for executable in [r"C:\Agents\agy.cmd", r"C:\Agents\agy.BAT"] {
            let command = windowless_shell_command(executable, &version, None, None);
            assert!(command.get_program().to_string_lossy().ends_with("cmd.exe"));
        }
        for arguments in [vec![], vec!["--version".into(), "--help".into()]] {
            let command = windowless_shell_command(r"C:\Agents\agy.exe", &arguments, None, None);
            assert_eq!(command.get_program(), r"C:\Agents\agy.exe");
        }
        assert!(!starts_without_shell("agy.exe"));
        assert!(!starts_without_shell(r"C:\Windows\System32\cmd.exe"));
    }

    #[cfg(feature = "async-process")]
    #[test]
    fn async_version_probe_uses_the_same_direct_native_path() {
        let executable = r"C:\Program Files\%ALERA_PROBE%\agy.EXE";
        let arguments = vec!["--version".to_owned()];
        let command = windowless_async_shell_command(executable, &arguments, None, None);
        assert_eq!(
            command.as_std().get_program(),
            std::ffi::OsStr::new(executable)
        );
        assert_eq!(
            command.as_std().get_args().collect::<Vec<_>>(),
            vec![std::ffi::OsStr::new("--version")]
        );
        let shim = windowless_async_shell_command(r"C:\Agents\agy.cmd", &arguments, None, None);
        assert!(shim
            .as_std()
            .get_program()
            .to_string_lossy()
            .ends_with("cmd.exe"));
    }
}

#[cfg(test)]
mod powershell_quoting_tests {
    use super::powershell_single_quoted;

    #[test]
    fn every_single_quote_of_powershell_is_doubled_and_kept() {
        for quote in ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'] {
            assert_eq!(
                powershell_single_quoted(&format!("a{quote}; calc #")),
                format!("'a{quote}{quote}; calc #'")
            );
        }
        // Double quotes and backticks mean nothing between single quotes.
        assert_eq!(
            powershell_single_quoted("\u{201C}$x\u{201D} `n \""),
            "'\u{201C}$x\u{201D} `n \"'"
        );
    }
}
