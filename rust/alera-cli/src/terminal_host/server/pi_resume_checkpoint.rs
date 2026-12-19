use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::managed_agent_launch::ManagedAgentLaunch;

// Pi can interpret --session <UUID> as a prefix and offer to fork a
// different project's conversation. Resume only a unique local checkpoint,
// then pass its verified file path to the provider. Read the header only.
const MAX_DIRECTORY_ENTRIES: usize = 16_384;
const MAX_HEADER_BYTES: usize = 16_384;

fn unavailable() -> HostError {
    HostError::state("Pi saved session could not be verified in its original workspace. Keeping the Agent tab without starting a new conversation.")
}

fn env<'a>(values: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    values
        .get(key)
        .or_else(|| {
            if cfg!(windows) {
                values
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(key))
                    .map(|(_, value)| value)
            } else {
                None
            }
        })
        .map(String::as_str)
        .filter(|value| !value.is_empty())
}

fn pi_executable(executable: &str) -> bool {
    matches!(
        executable
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "pi" | "pi.exe" | "pi.cmd" | "pi.bat"
    )
}

pub(super) fn bare_pi_launch(command: &str) -> Option<ManagedAgentLaunch> {
    let executable = command.trim();
    if !matches!(
        executable.to_ascii_lowercase().as_str(),
        "pi" | "pi.exe" | "pi.cmd" | "pi.bat"
    ) {
        return None;
    }
    Some(ManagedAgentLaunch {
        executable: executable.to_owned(),
        arguments: vec![],
    })
}

fn explicit_session_directory(launch: &ManagedAgentLaunch) -> HostResult<Option<&str>> {
    if !pi_executable(&launch.executable) {
        return Err(unavailable());
    }
    let mut args = launch.arguments.iter().map(String::as_str);
    let mut directory = None;
    while let Some(arg) = args.next() {
        // An explicit session selector, ephemeral or non-interactive mode
        // must never be rewritten into an automatic persistent resume.
        let (flag, attached) = arg
            .split_once('=')
            .map_or((arg, None), |(flag, value)| (flag, Some(value)));
        if matches!(
            flag,
            "--" | "--no-session"
                | "--session"
                | "--session-id"
                | "--continue"
                | "-c"
                | "--resume"
                | "-r"
                | "--fork"
                | "--mode"
                | "--print"
                | "-p"
                | "--export"
        ) {
            return Err(unavailable());
        }
        if flag == "--session-dir" {
            let value = attached
                .or_else(|| args.next())
                .filter(|value| !value.is_empty() && !value.starts_with('-'))
                .ok_or_else(unavailable)?;
            if directory.replace(value).is_some() {
                return Err(unavailable());
            }
        }
    }
    Ok(directory)
}

fn default_session_directory(agent_dir: &Path, cwd: &Path) -> Option<PathBuf> {
    let cwd = cwd.to_str()?;
    let relative = cwd.strip_prefix(['/', '\\']).unwrap_or(cwd);
    let workspace = relative.replace(['/', '\\', ':'], "-");
    Some(agent_dir.join("sessions").join(format!("--{workspace}--")))
}

fn exact_pi_file(directory: &Path, original_cwd: &Path, native_id: &str) -> HostResult<PathBuf> {
    let dir = dunce::canonicalize(directory).map_err(|_| unavailable())?;
    let cwd = dunce::canonicalize(original_cwd).map_err(|_| unavailable())?;
    let suffix = format!("_{native_id}.jsonl");
    let entries = std::fs::read_dir(&dir).map_err(|_| unavailable())?;
    let mut found = None;
    for (count, entry) in entries.enumerate() {
        if count >= MAX_DIRECTORY_ENTRIES {
            return Err(unavailable());
        }
        let entry = entry.map_err(|_| unavailable())?;
        if !entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.ends_with(&suffix))
        {
            continue;
        }
        if !entry.file_type().map_err(|_| unavailable())?.is_file() || found.is_some() {
            return Err(unavailable());
        }
        let candidate = dunce::canonicalize(entry.path()).map_err(|_| unavailable())?;
        if candidate.parent() != Some(dir.as_path()) {
            return Err(unavailable());
        }
        let file = std::fs::File::open(&candidate).map_err(|_| unavailable())?;
        let mut header = Vec::new();
        let size = BufReader::new(file.take(MAX_HEADER_BYTES as u64 + 1))
            .read_until(b'\n', &mut header)
            .map_err(|_| unavailable())?;
        if size == 0 || size > MAX_HEADER_BYTES {
            return Err(unavailable());
        }
        let header: Value = serde_json::from_slice(&header).map_err(|_| unavailable())?;
        let stored_cwd = header["cwd"]
            .as_str()
            .map(Path::new)
            .filter(|path| path.is_absolute())
            .and_then(|path| dunce::canonicalize(path).ok());
        if header["type"] != "session"
            || header["id"] != native_id
            || stored_cwd.as_ref() != Some(&cwd)
        {
            return Err(unavailable());
        }
        found = Some(candidate);
    }
    found.ok_or_else(unavailable)
}

/// For local Pi terminal restore only. No provider client, transcript body,
/// other-workspace scan, or search for a nearby/latest filename.
pub(super) fn prepare_exact_pi_resume(
    mut launch: ManagedAgentLaunch,
    native_id: &str,
    cwd: &Path,
    environment: &BTreeMap<String, String>,
) -> HostResult<ManagedAgentLaunch> {
    if !uuid::Uuid::parse_str(native_id)
        .ok()
        .is_some_and(|id| id.to_string() == native_id)
    {
        return Err(unavailable());
    }
    let dir = if let Some(directory) = explicit_session_directory(&launch)?
        .or_else(|| env(environment, "PI_CODING_AGENT_SESSION_DIR"))
    {
        cwd.join(directory)
    } else {
        let agent_dir = env(environment, "PI_CODING_AGENT_DIR")
            .map(|dir| cwd.join(dir))
            .or_else(|| {
                env(
                    environment,
                    if cfg!(windows) { "USERPROFILE" } else { "HOME" },
                )
                .map(Path::new)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".pi/agent"))
            })
            .ok_or_else(unavailable)?;
        default_session_directory(&agent_dir, cwd).ok_or_else(unavailable)?
    };
    let path = exact_pi_file(&dir, cwd, native_id)?;
    // This is typed into an interactive shell. Its generic quoting does not
    // disable cmd.exe environment expansion or protect terminal control bytes.
    let path = path
        .to_str()
        .filter(|path| {
            !path.chars().any(char::is_control)
                && (!cfg!(windows) || !path.contains(['%', '!', '"']))
        })
        .ok_or_else(unavailable)?;
    launch.arguments.extend(["--session".into(), path.into()]);
    Ok(launch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SAVED: &str = "550e8400-e29b-41d4-a716-446655440081";
    const OTHER: &str = "550e8400-e29b-41d4-a716-446655440082";

    fn write_session(
        directory: &Path,
        stamp: &str,
        filename_id: &str,
        header_id: &str,
        cwd: &Path,
    ) -> PathBuf {
        std::fs::create_dir_all(directory).unwrap();
        let file = directory.join(format!("{stamp}_{filename_id}.jsonl"));
        std::fs::write(
            &file,
            format!(
                "{}\n\n",
                json!({"type":"session","version":3,"id":header_id,"cwd":cwd})
            ),
        )
        .unwrap();
        dunce::canonicalize(file).unwrap()
    }

    #[test]
    fn pi_reopens_exact_file_among_two_sessions_in_one_worktree() {
        let root = tempfile::tempdir().unwrap();
        let cwd = root.path().join("Workbench Folder");
        std::fs::create_dir(&cwd).unwrap();
        let agent = root.path().join("Pi Profile");
        let sessions = default_session_directory(&agent, &cwd).unwrap();
        let expected = write_session(&sessions, "2026-01-01", SAVED, SAVED, &cwd);
        write_session(&sessions, "2026-01-02", OTHER, OTHER, &cwd);
        let env = BTreeMap::from([(
            "PI_CODING_AGENT_DIR".into(),
            agent.to_string_lossy().into_owned(),
        )]);
        let launch = ManagedAgentLaunch {
            executable: "C:/Portable Tools/pi.cmd".into(),
            arguments: vec!["--thinking".into(), "high".into()],
        };
        let resumed = prepare_exact_pi_resume(launch, SAVED, &cwd, &env).unwrap();
        assert_eq!(
            resumed.arguments,
            [
                "--thinking",
                "high",
                "--session",
                expected.to_str().unwrap()
            ]
        );
    }

    #[test]
    fn pi_rejects_missing_mismatched_ambiguous_and_other_worktree_checkpoints() {
        let root = tempfile::tempdir().unwrap();
        let cwd = root.path().join("current");
        let other = root.path().join("outside");
        let sessions = root.path().join("overridden");
        for folder in [&cwd, &other, &sessions] {
            std::fs::create_dir(folder).unwrap();
        }
        let launch = bare_pi_launch("pi").unwrap();
        let env = BTreeMap::from([(
            "PI_CODING_AGENT_SESSION_DIR".into(),
            sessions.to_string_lossy().into_owned(),
        )]);
        let reopen = || prepare_exact_pi_resume(launch.clone(), SAVED, &cwd, &env);
        let prefix = format!("{SAVED}-suffix");
        write_session(&sessions, "prefix", &prefix, &prefix, &cwd);
        assert!(reopen().is_err());
        let bad = write_session(&sessions, "wrong-id", SAVED, OTHER, &cwd);
        assert!(reopen().is_err());
        std::fs::remove_file(bad).unwrap();
        let bad = write_session(&sessions, "wrong-cwd", SAVED, SAVED, &other);
        assert!(reopen().is_err());
        std::fs::remove_file(bad).unwrap();
        write_session(&sessions, "duplicate-1", SAVED, SAVED, &cwd);
        write_session(&sessions, "duplicate-2", SAVED, SAVED, &cwd);
        assert!(reopen().is_err());
    }

    #[test]
    fn pi_preserves_explicit_safe_session_storage_but_never_rewrites_other_launch_modes() {
        let root = tempfile::tempdir().unwrap();
        let cwd = root.path();
        let directory = cwd.join("relative override");
        let expected = write_session(&directory, "first", SAVED, SAVED, cwd);
        let mut launch = bare_pi_launch("Pi.CMD").unwrap();
        launch.arguments = vec!["--session-dir".into(), "relative override".into()];
        let resumed =
            prepare_exact_pi_resume(launch.clone(), SAVED, cwd, &BTreeMap::new()).unwrap();
        assert_eq!(resumed.arguments[3], expected.to_str().unwrap());
        for option in [
            "--no-session",
            "-r",
            "--continue",
            "--fork=x",
            "--session-id=x",
            "--mode=rpc",
            "--session=x",
            "-p",
            "--",
        ] {
            let mut conflicting = launch.clone();
            conflicting.arguments.push(option.into());
            assert!(prepare_exact_pi_resume(conflicting, SAVED, cwd, &BTreeMap::new()).is_err());
        }
        assert!(bare_pi_launch("pi --session something").is_none());
        assert!(bare_pi_launch("pi && echo other").is_none());
        assert!(prepare_exact_pi_resume(launch, "--continue", cwd, &BTreeMap::new()).is_err());
    }
}
