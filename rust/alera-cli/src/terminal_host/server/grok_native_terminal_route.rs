use std::collections::BTreeMap;
#[cfg(not(windows))]
use std::io::Read;
use std::path::{Path, PathBuf};

use alera_core::runtime::WorkspaceTabRecord;

use super::super::terminal_startup_commands::{initial_command, initial_managed_agent_launch};
use super::{bare_local_hook_launch, grok_home, resolve_standard_launcher};
#[cfg(windows)]
use super::{executable_name, local_path};

pub(in crate::terminal_host::server) struct GrokTerminalRoute {
    pub launcher: PathBuf,
    pub home: PathBuf,
    pub portable: bool,
}

pub(in crate::terminal_host::server) fn grok_terminal_route_for_tab(
    tab: &WorkspaceTabRecord,
    environment: &BTreeMap<String, String>,
) -> Option<GrokTerminalRoute> {
    let launch = initial_managed_agent_launch(tab).ok()?.or_else(|| {
        initial_command(tab)
            .ok()?
            .as_deref()
            .and_then(|command| bare_local_hook_launch(command, "grok"))
    })?;
    let launcher = resolve_standard_launcher(&launch.executable, "grok", environment)?;
    grok_terminal_route(launcher, environment)
}

pub(crate) fn portable_grok_home_for_launcher(
    launcher: &Path,
    environment: &BTreeMap<String, String>,
) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        grok_terminal_route(launcher.to_path_buf(), environment)
            .filter(|route| route.portable)
            .map(|route| route.home)
    }
    #[cfg(not(windows))]
    {
        let _ = (launcher, environment);
        None
    }
}

#[cfg(not(test))]
pub(crate) fn portable_grok_installation_root_for_launcher(
    launcher: &Path,
    environment: &BTreeMap<String, String>,
) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let route = grok_terminal_route(launcher.to_path_buf(), environment)?;
        if !route.portable {
            return None;
        }
        let launcher = dunce::canonicalize(&route.launcher).ok()?;
        let directory = launcher.parent()?;
        let package = if directory.file_name()?.to_str()?.eq_ignore_ascii_case("bin") {
            directory.parent()?
        } else {
            directory
        };
        dunce::canonicalize(package).ok()
    }
    #[cfg(not(windows))]
    {
        let _ = (launcher, environment);
        None
    }
}

#[cfg(windows)]
fn script_text(path: &Path) -> Option<String> {
    let raw = super::bounded_file(path, 8193)?;
    if raw.len() > 8192 {
        return None;
    }
    String::from_utf8(raw).ok()
}

#[cfg(windows)]
fn local_prospective_dir(path: &Path, depth: u8) -> Option<PathBuf> {
    if !local_path(path) {
        return None;
    }
    match std::fs::symlink_metadata(path) {
        Ok(_) => dunce::canonicalize(path)
            .ok()
            .filter(|p| local_path(p) && p.is_dir()),
        Err(e) if depth > 0 && e.kind() == std::io::ErrorKind::NotFound => {
            Some(local_prospective_dir(path.parent()?, depth - 1)?.join(path.file_name()?))
        }
        _ => None,
    }
}

#[cfg(windows)]
fn exact_script_lines(script: &str, required: &[&str], optional_tail: &[&str]) -> bool {
    let mut lines = script
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    if !required.iter().all(|expected| {
        lines
            .next()
            .is_some_and(|line| line.eq_ignore_ascii_case(expected))
    }) {
        return false;
    }
    let mut cursor = 0;
    for line in lines {
        let Some(index) = optional_tail[cursor..]
            .iter()
            .position(|expected| line.eq_ignore_ascii_case(expected))
        else {
            return false;
        };
        cursor += index + 1;
    }
    true
}

#[cfg(windows)]
pub(super) fn grok_terminal_route(
    launcher: PathBuf,
    environment: &BTreeMap<String, String>,
) -> Option<GrokTerminalRoute> {
    let native = |path: &Path| {
        path.file_name()?
            .to_str()?
            .eq_ignore_ascii_case("grok.exe")
            .then_some(())?;
        (local_path(path) && path.is_file()).then_some(())
    };
    if native(&launcher).is_some() {
        if let Some(home) = scoop_portable_home_from_executable(&launcher) {
            return Some(GrokTerminalRoute {
                launcher,
                home,
                portable: true,
            });
        }
        return Some(GrokTerminalRoute {
            launcher,
            home: grok_home(environment)?,
            portable: false,
        });
    }

    // The Scoop shim is only one redirect. Use the verified package wrapper
    // itself, not the redirect and not its executable (which would lose the
    // original USERPROFILE, HOME, config/data directories and GROK_HOME).
    let body = script_text(&launcher)?;
    let lines = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    let parse_redirect = |line: &str| {
        let rest = line.strip_prefix("@\"")?;
        let (target, end) = rest.split_once('"')?;
        (end.trim() == "%*"
            && executable_name(target, "grok")
            && local_path(Path::new(target))
            && !target.contains(['%', '!', '"', '^', '&', '|', '<', '>']))
        .then(|| PathBuf::from(target))
    };
    let wrapper = match lines.as_slice() {
        [forward] if parse_redirect(forward).is_some() => {
            dunce::canonicalize(parse_redirect(forward)?).ok()?
        }
        [comment, forward] if parse_redirect(forward).is_some() => {
            let target = parse_redirect(forward)?;
            let expected = format!("@rem {}", target.to_str()?);
            if !comment.eq_ignore_ascii_case(&expected) {
                return None;
            }
            dunce::canonicalize(target).ok()?
        }
        _ => launcher,
    };
    if !local_path(&wrapper) || wrapper.to_str()?.contains(['%', '!', '"', '\r', '\n']) {
        return None;
    }
    let bin = wrapper.parent()?;
    let package = bin.parent()?;
    if bin.file_name()?.to_str()? != "bin"
        || !package
            .parent()?
            .file_name()?
            .to_str()?
            .eq_ignore_ascii_case("grok_portable")
    {
        return None;
    }
    let wrapper_body = script_text(&wrapper)?;
    let wrapper_lines = [
        "@echo off",
        "setlocal",
        "call \"%~dp0_grok-env.cmd\"",
        "\"%GROK_PORTABLE_ROOT%\\grok.exe\" %*",
        "exit /b %ERRORLEVEL%",
    ];
    // Newer packages run the copy that Grok updated inside its own home.
    let self_updating_lines = [
        "@echo off",
        "setlocal",
        "call \"%~dp0_grok-env.cmd\"",
        "set \"GROK_EXE=%GROK_PORTABLE_ROOT%\\grok.exe\"",
        "if exist \"%USERPROFILE%\\.grok\\bin\\grok.exe\" set \"GROK_EXE=%USERPROFILE%\\.grok\\bin\\grok.exe\"",
        "\"%GROK_EXE%\" %*",
        "exit /b %ERRORLEVEL%",
    ];
    if !exact_script_lines(&wrapper_body, &wrapper_lines, &[])
        && !exact_script_lines(&wrapper_body, &self_updating_lines, &[])
    {
        return None;
    }
    let helper = bin.join("_grok-env.cmd");
    if dunce::canonicalize(&helper).ok()? != helper {
        return None;
    }
    let helper_source = script_text(&helper)?;
    let helper_required = [
        "@echo off",
        "set \"GROK_PORTABLE_ROOT=%~dp0..\"",
        "for %%I in (\"%GROK_PORTABLE_ROOT%\") do set \"GROK_PORTABLE_ROOT=%%~fI\"",
        "set \"USERPROFILE=%GROK_PORTABLE_ROOT%\\data\\home\"",
        "set \"HOME=%GROK_PORTABLE_ROOT%\\data\\home\"",
        "set \"APPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Roaming\"",
        "set \"LOCALAPPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Local\"",
        "set \"GROK_BIN_DIR=%GROK_PORTABLE_ROOT%\"",
        "set \"GROK_HOME=%USERPROFILE%\\.grok\"",
    ];
    let helper_optional = [
        "for /d %%G in (\"%GROK_PORTABLE_ROOT%\\runtime\\git\\*\") do if exist \"%%~fG\\cmd\\git.exe\" set \"PATH=%%~fG\\cmd;%PATH%\"",
        "set \"GROK_CHANNEL=stable\"",
        "if not exist \"%USERPROFILE%\\.grok\" mkdir \"%USERPROFILE%\\.grok\" 2>nul",
        "if not exist \"%APPDATA%\" mkdir \"%APPDATA%\" 2>nul",
        "if not exist \"%LOCALAPPDATA%\" mkdir \"%LOCALAPPDATA%\" 2>nul",
    ];
    if !exact_script_lines(&helper_source, &helper_required, &helper_optional) {
        return None;
    }
    let executable = dunce::canonicalize(package.join("grok.exe")).ok()?;
    native(&executable)?;
    // Scoop may link package data to its persistent storage. Pin the actual
    // local destination, never a different account's process-wide home.
    let home = local_prospective_dir(&package.join("data/home/.grok"), 3)?;
    Some(GrokTerminalRoute {
        launcher: wrapper,
        home,
        portable: true,
    })
}

#[cfg(windows)]
fn scoop_portable_home_from_executable(executable: &Path) -> Option<PathBuf> {
    let executable_directory = executable.parent()?;
    let package = if executable_directory
        .file_name()?
        .to_str()?
        .eq_ignore_ascii_case("bin")
    {
        executable_directory.parent()?
    } else {
        executable_directory
    };
    if !package
        .parent()?
        .file_name()?
        .to_str()?
        .eq_ignore_ascii_case("grok_portable")
    {
        return None;
    }
    local_prospective_dir(&package.join("data/home/.grok"), 3)
}

#[cfg(not(windows))]
pub(super) fn grok_terminal_route(
    launcher: PathBuf,
    environment: &BTreeMap<String, String>,
) -> Option<GrokTerminalRoute> {
    let mut magic = [0_u8; 2];
    std::fs::File::open(&launcher)
        .ok()?
        .read_exact(&mut magic)
        .ok()?;
    (magic != *b"#!").then_some(())?;
    Some(GrokTerminalRoute {
        launcher,
        home: grok_home(environment)?,
        portable: false,
    })
}
