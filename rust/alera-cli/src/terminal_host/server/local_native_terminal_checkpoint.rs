use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use alera_core::runtime::WorkspaceTabRecord;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::managed_agent_launch::ManagedAgentLaunch;

use super::agent_title_state::AgentTitleState;
use super::terminal_startup_commands::{tab_agent_type, user_agent_recovery_allowed};

#[path = "grok_native_terminal_source.rs"]
mod grok_source;
use grok_source::verify_grok;
pub(super) use grok_source::{
    grok_hook_id, grok_terminal_hook_activation, grok_terminal_hook_checkpoint,
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct LocalNativeTerminalCheckpoint {
    pub transcript: String,
    pub cwd: String,
}

pub(super) fn saved_local_hook_resume(tab: &WorkspaceTabRecord) -> Option<&str> {
    if tab.kind != "terminal"
        || tab.payload["spawnOnCreate"] != true
        || !user_agent_recovery_allowed(tab)
    {
        return None;
    }
    let agent = tab_agent_type(tab)?;
    if !matches!(agent, "agy" | "grok") {
        return None;
    }
    let state = AgentTitleState::read(tab)?;
    // An unverified native ID still marks a saved conversation. Preserve the
    // tab and refuse a fresh launch if its exact checkpoint cannot be proven.
    (state.local_native_terminal_launch_started.as_deref() == Some(agent)
        || (state.agent.as_deref() == Some(agent) && state.native_id.is_some()))
    .then_some(agent)
}

fn unavailable(agent: &str) -> HostError {
    let label = if agent == "agy" {
        "Antigravity"
    } else {
        "Grok"
    };
    HostError::state(format!(
        "{label} saved session could not be verified in its original local workspace and account. The Agent tab was kept."
    ))
}

pub(super) fn canonical_native_id(id: &str) -> bool {
    Uuid::parse_str(id)
        .ok()
        .is_some_and(|v| v.to_string() == id)
}

fn env<'a>(values: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    values
        .get(key)
        .or_else(|| {
            cfg!(windows)
                .then(|| {
                    values
                        .iter()
                        .find_map(|(k, v)| k.eq_ignore_ascii_case(key).then_some(v))
                })
                .flatten()
        })
        .map(String::as_str)
        .filter(|v| !v.is_empty())
}

fn home(values: &BTreeMap<String, String>) -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let dir = PathBuf::from(env(values, key)?);
    dir.is_absolute().then_some(dir)
}

fn grok_home(values: &BTreeMap<String, String>) -> Option<PathBuf> {
    let path = match env(values, "GROK_HOME") {
        None => home(values)?.join(".grok"),
        Some("~") => home(values)?,
        Some(v) => v
            .strip_prefix("~/")
            .or_else(|| v.strip_prefix("~\\"))
            .and_then(|tail| home(values).map(|home| home.join(tail)))
            .unwrap_or_else(|| PathBuf::from(v)),
    };
    path.is_absolute()
        .then(|| dunce::canonicalize(path).ok())
        .flatten()
}

fn local_path(path: &Path) -> bool {
    let path = dunce::simplified(path);
    path.is_absolute()
        && !path.to_string_lossy().starts_with(r"\\")
        && !path.to_string_lossy().starts_with("//")
}

pub(super) fn executable_name(name: &str, agent: &str) -> bool {
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        name.strip_prefix(agent),
        Some("" | ".exe" | ".cmd" | ".bat")
    )
}

pub(super) fn bare_local_hook_launch(command: &str, agent: &str) -> Option<ManagedAgentLaunch> {
    let executable = command.trim();
    (executable.eq_ignore_ascii_case(agent)
        || (cfg!(windows) && executable.eq_ignore_ascii_case(&format!("{agent}.exe"))))
    .then(|| ManagedAgentLaunch {
        executable: executable.to_owned(),
        arguments: vec![],
    })
}

fn resolve_standard_launcher(
    launch: &str,
    agent: &str,
    values: &BTreeMap<String, String>,
) -> Option<PathBuf> {
    if !executable_name(launch, agent) {
        return None;
    }
    let path = PathBuf::from(launch);
    let chosen = if path.is_absolute() {
        path
    } else {
        if path.components().count() != 1 {
            return None;
        }
        let pathext = env(values, "PATHEXT").unwrap_or(".COM;.EXE;.BAT;.CMD");
        let candidates: Vec<String> = if cfg!(windows) && path.extension().is_none() {
            pathext
                .split(';')
                .filter(|suffix| {
                    matches!(
                        suffix.to_ascii_lowercase().as_str(),
                        ".exe" | ".bat" | ".cmd"
                    )
                })
                .map(|suffix| format!("{launch}{suffix}"))
                .collect()
        } else {
            vec![launch.to_owned()]
        };
        std::env::split_paths(env(values, "PATH")?)
            .filter(|path| local_path(path))
            .find_map(|dir| {
                candidates
                    .iter()
                    .map(|name| dir.join(name))
                    .find(|path| path.is_file())
            })?
    };
    let chosen = dunce::canonicalize(chosen).ok()?;
    // Keep known basename, absolute local identity, and an unambiguous shell
    // token. Do not resolve from the untrusted workspace's current directory.
    (local_path(&chosen)
        && chosen.is_file()
        && chosen.to_str().is_some_and(|value| {
            !value.contains(['%', '!', '"', '\r', '\n']) && executable_name(value, agent)
        }))
    .then_some(chosen)
}

fn preserved_options<'a>(
    launch: &'a ManagedAgentLaunch,
    agent: &str,
) -> Option<(Vec<String>, Option<&'a str>)> {
    let mut kept = Vec::new();
    let mut root = None;
    let mut args = launch.arguments.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let (flag, joined) = arg
            .split_once('=')
            .map_or((arg, None), |(f, v)| (f, Some(v)));
        match flag {
            "--model" | "-m" | "--effort" | "--agent" => {
                let value = joined.or_else(|| args.next())?;
                if value.starts_with('-')
                    || value.is_empty()
                    || value.contains(['%', '!', '"', '\r', '\n'])
                {
                    return None;
                }
                kept.extend([flag.to_owned(), value.to_owned()]);
            }
            "--mode" if agent == "agy" => {
                let value = joined.or_else(|| args.next())?;
                if !matches!(value, "accept-edits" | "plan") {
                    return None;
                }
                kept.extend([flag.to_owned(), value.to_owned()]);
            }
            "--sandbox" if agent == "agy" && joined.is_none() => kept.push(flag.to_owned()),
            "--permission-mode" | "--sandbox" if agent == "grok" => {
                let value = joined.or_else(|| args.next())?;
                let allowed = if flag == "--permission-mode" {
                    matches!(
                        value,
                        "default"
                            | "acceptEdits"
                            | "auto"
                            | "dontAsk"
                            | "bypassPermissions"
                            | "plan"
                    )
                } else {
                    matches!(
                        value,
                        "off" | "workspace" | "devbox" | "read-only" | "strict"
                    )
                };
                if !allowed {
                    return None;
                }
                kept.extend([flag.to_owned(), value.to_owned()]);
            }
            "--disable-web-search" if agent == "grok" && joined.is_none() => {
                kept.push(flag.to_owned())
            }
            "--gemini_dir" if agent == "agy" && root.is_none() => {
                let value = joined.or_else(|| args.next())?;
                if !local_path(Path::new(value)) || value.contains(['%', '!', '"', '\r', '\n']) {
                    return None;
                }
                root = Some(value);
                kept.push(format!("--gemini_dir={value}"));
            }
            // A custom mode may already supply a session, overwrite a root,
            // enable networking on start, or include an initial prompt.
            _ => return None,
        }
    }
    Some((kept, root))
}

fn portable_agy_root(launcher: &Path) -> Option<Option<PathBuf>> {
    if cfg!(windows)
        && launcher
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Some(None);
    }
    // Known Scoop portable wrapper pins --gemini_dir before forwarding argv.
    // Non-Windows official agy is a binary with the basename "agy".
    let roots = crate::agent_status::agy_cli_roots_for_launcher(launcher);
    if roots.len() == 1 {
        return Some(Some(dunce::canonicalize(&roots[0]).ok()?));
    }
    if roots.is_empty() && !cfg!(windows) && launcher.extension().is_none() {
        let mut magic = [0_u8; 2];
        std::fs::File::open(launcher)
            .ok()?
            .read_exact(&mut magic)
            .ok()?;
        if magic != *b"#!" {
            return Some(None);
        }
    }
    None
}

/// Agy proof is saved by the existing verified PreInvocation path, which
/// already checked the mounted workspace and exact native transcript path.
fn verify_agy(root: &Path, native_id: &str, transcript: &str) -> Option<()> {
    let expected = root
        .join("brain")
        .join(native_id)
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl");
    let canonical = dunce::canonicalize(&expected).ok()?;
    (canonical == expected
        && canonical == dunce::simplified(Path::new(transcript))
        && canonical.is_file())
    .then_some(())
}

#[cfg(windows)]
fn grok_binary(launcher: PathBuf) -> Option<PathBuf> {
    let native = |path: &Path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("grok.exe"))
            && path.is_file()
            && local_path(path)
    };
    if native(&launcher) {
        return Some(launcher);
    }
    // Recognize the installed Scoop redirect plus the documented executable
    // in its portable package. Custom wrappers can change home/cwd or mode.
    let mut wrapper = launcher;
    let raw = bounded_file(&wrapper, 8193)?;
    if raw.len() > 8192 {
        return None;
    }
    let body = std::str::from_utf8(&raw).ok()?;
    let redirected = body
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("@\"")?;
            let (target, end) = rest.split_once('"')?;
            (end.trim() == "%*" && executable_name(target, "grok") && local_path(Path::new(target)))
                .then(|| PathBuf::from(target))
        })
        .collect::<Vec<_>>();
    if !redirected.is_empty() {
        let [target] = redirected.as_slice() else {
            return None;
        };
        wrapper = dunce::canonicalize(target).ok()?;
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
    let raw = bounded_file(&wrapper, 8193)?;
    if raw.len() > 8192
        || !std::str::from_utf8(&raw)
            .ok()?
            .lines()
            .any(|line| line.trim() == "\"%GROK_PORTABLE_ROOT%\\grok.exe\" %*")
    {
        return None;
    }
    let binary = dunce::canonicalize(package.join("grok.exe")).ok()?;
    native(&binary).then_some(binary)
}

#[cfg(not(windows))]
fn grok_binary(launcher: PathBuf) -> Option<PathBuf> {
    let mut magic = [0_u8; 2];
    std::fs::File::open(&launcher)
        .ok()?
        .read_exact(&mut magic)
        .ok()?;
    (magic != *b"#!").then_some(launcher)
}

#[cfg(unix)]
pub(super) fn pin_grok_home_for_login_shell(
    mut launch: ManagedAgentLaunch,
    home: &str,
) -> HostResult<ManagedAgentLaunch> {
    let env_bin = ["/usr/bin/env", "/bin/env"]
        .into_iter()
        .find(|path| Path::new(path).is_file())
        .ok_or_else(|| unavailable("grok"))?;
    launch.arguments.insert(
        0,
        std::mem::replace(&mut launch.executable, env_bin.to_owned()),
    );
    launch.arguments.insert(0, format!("GROK_HOME={home}"));
    Ok(launch)
}

#[cfg(not(unix))]
pub(super) fn pin_grok_home_for_login_shell(
    launch: ManagedAgentLaunch,
    _home: &str,
) -> HostResult<ManagedAgentLaunch> {
    Ok(launch)
}

pub(super) struct ExactLocalNativeLaunch {
    pub launch: ManagedAgentLaunch,
    pub grok_home: Option<String>,
}

pub(super) fn prepare_exact_local_hook_resume(
    tab: &WorkspaceTabRecord,
    agent: &str,
    mut launch: ManagedAgentLaunch,
    cwd: &Path,
    environment: &BTreeMap<String, String>,
) -> HostResult<ExactLocalNativeLaunch> {
    let verified = (|| {
        let state = AgentTitleState::read(tab)?;
        let native = state
            .native_id
            .as_deref()
            .filter(|id| canonical_native_id(id))?;
        let checkpoint = state.local_native_terminal_checkpoint?;
        let cwd = dunce::canonicalize(cwd)
            .ok()
            .filter(|path| local_path(path) && path.is_dir())?;
        if cwd != Path::new(&checkpoint.cwd) || state.agent.as_deref() != Some(agent) {
            return None;
        }
        let mut resolved = resolve_standard_launcher(&launch.executable, agent, environment)?;
        let (arguments, explicit_root) = preserved_options(&launch, agent)?;
        let mut grok_pinned = None;
        let flag = match agent {
            "agy" => {
                if tab
                    .payload
                    .get("agyAccountId")
                    .is_some_and(|v| !v.is_null() && v.as_str() != Some("default"))
                {
                    return None;
                }
                let portable_root = portable_agy_root(&resolved)?;
                let root = match (portable_root, explicit_root) {
                    (Some(root), None) => root,
                    (None, Some(value)) => {
                        dunce::canonicalize(Path::new(value).join("antigravity-cli")).ok()?
                    }
                    (None, None) => {
                        dunce::canonicalize(home(environment)?.join(".gemini/antigravity-cli"))
                            .ok()?
                    }
                    _ => return None,
                };
                if !local_path(&root) {
                    return None;
                }
                verify_agy(&root, native, &checkpoint.transcript)?;
                "--conversation"
            }
            "grok" => {
                let root = grok_home(environment)?;
                if !local_path(&root) {
                    return None;
                }
                verify_grok(&root, &cwd, native, Path::new(&checkpoint.transcript), true)?;
                resolved = grok_binary(resolved)?;
                grok_pinned = Some(root.to_str()?.to_owned());
                "--resume"
            }
            _ => return None,
        };
        launch.executable = resolved.to_str()?.to_owned();
        launch.arguments = arguments;
        launch
            .arguments
            .extend([flag.to_owned(), native.to_owned()]);
        Some(ExactLocalNativeLaunch {
            launch,
            grok_home: grok_pinned,
        })
    })();
    verified.ok_or_else(|| unavailable(agent))
}

fn bounded_file(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(cap)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

#[cfg(test)]
#[path = "local_native_terminal_checkpoint_tests.rs"]
mod tests;
