use std::collections::BTreeMap;
#[cfg(not(windows))]
use std::io::Read;
use std::path::{Path, PathBuf};

use alera_core::runtime::WorkspaceTabRecord;

use super::super::terminal_startup_commands::{initial_command, initial_managed_agent_launch};
use super::{
    bare_local_hook_launch, executable_name, grok_home, local_path, resolve_standard_launcher,
};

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
    let redirected = body
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("@\"")?;
            let (target, end) = rest.split_once('"')?;
            (end.trim() == "%*" && executable_name(target, "grok") && local_path(Path::new(target)))
                .then(|| PathBuf::from(target))
        })
        .collect::<Vec<_>>();
    let wrapper = match redirected.as_slice() {
        [] => launcher,
        [target] => dunce::canonicalize(target).ok()?,
        _ => return None,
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
    let body = script_text(&wrapper)?;
    let runs = |needle: &str| {
        body.lines()
            .filter(|line| line.trim().eq_ignore_ascii_case(needle))
            .count()
            == 1
    };
    if !runs("call \"%~dp0_grok-env.cmd\"") || !runs("\"%GROK_PORTABLE_ROOT%\\grok.exe\" %*") {
        return None;
    }
    let helper = bin.join("_grok-env.cmd");
    if dunce::canonicalize(&helper).ok()? != helper {
        return None;
    }
    let helper_source = script_text(&helper)?;
    let required = [
        ("GROK_PORTABLE_ROOT", "%~dp0.."),
        ("USERPROFILE", "%GROK_PORTABLE_ROOT%\\data\\home"),
        ("HOME", "%GROK_PORTABLE_ROOT%\\data\\home"),
        ("APPDATA", "%GROK_PORTABLE_ROOT%\\data\\AppData\\Roaming"),
        ("LOCALAPPDATA", "%GROK_PORTABLE_ROOT%\\data\\AppData\\Local"),
        ("GROK_BIN_DIR", "%GROK_PORTABLE_ROOT%"),
        ("GROK_HOME", "%USERPROFILE%\\.grok"),
    ];
    for (key, expected) in required {
        let assignments = helper_source
            .lines()
            .filter_map(|line| {
                let line = line.trim().trim_start_matches('@');
                let arg = line.get(4..)?;
                if !line.get(..4)?.eq_ignore_ascii_case("set ") {
                    return None;
                }
                let (name, value) = arg.trim().trim_matches('"').split_once('=')?;
                name.eq_ignore_ascii_case(key).then_some(value)
            })
            .collect::<Vec<_>>();
        let [value] = assignments.as_slice() else {
            return None;
        };
        if !value.eq_ignore_ascii_case(expected) {
            return None;
        }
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
