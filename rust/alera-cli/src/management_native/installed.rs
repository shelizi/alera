//! Whether the vendor program itself can be used, and what is wrong if not.
use alera_core::management_acp::NativeProgram;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Condvar, Mutex},
    time::{Duration, Instant, SystemTime},
};

/// A virus scanner may hold up the first start of a new version for more than
/// a minute, and starts over when the program is ended before that.
const VERSION_TIMEOUT: Duration = Duration::from_secs(120);
const LOOK_WAIT: Duration = Duration::from_secs(3);
const START_WAIT: Duration = Duration::from_secs(30);
/// A program may be in the middle of an update, so one bad answer says little.
const ATTEMPTS: usize = 2;
/// How long a failure is told before the program is asked again.
const ASK_AGAIN: Duration = Duration::from_secs(10);

/// How long to wait for a program that did not say its version yet.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Patience {
    /// The server waits for a list of Agents, and asks for it again.
    Look,
    /// The user asked to check again, so what failed before does not count.
    Again,
    /// An Agent is about to start.
    Start,
}

/// Why the vendor program cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NativeProblem {
    Missing(NativeProgram),
    Outdated(NativeProgram, [u64; 3]),
    /// It did not say its version in time. Asked again without the user.
    Unanswered(NativeProgram),
    /// It ends without a version, like a launcher whose program is gone.
    Broken(NativeProgram),
}

/// What a program says about its version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Told {
    Version([u64; 3]),
    /// In time, but not a version.
    Nonsense,
    Nothing,
}

fn dotted([major, minor, patch]: [u64; 3]) -> String {
    format!("{major}.{minor}.{patch}")
}

impl NativeProblem {
    /// Of several copies, the one to tell about. A slow one may be the right
    /// one, and among old ones the newest.
    pub(super) fn hope(self) -> (u8, [u64; 3]) {
        match self {
            Self::Missing(_) => (0, [0; 3]),
            Self::Broken(_) => (1, [0; 3]),
            Self::Outdated(_, found) => (2, found),
            Self::Unanswered(_) => (3, [0; 3]),
        }
    }

    /// The clients put it into the words of the user.
    pub(crate) fn details(self) -> Value {
        let (problem, program, found) = match self {
            Self::Missing(program) => ("missing", program, None),
            Self::Outdated(program, found) => ("outdated", program, Some(dotted(found))),
            Self::Unanswered(program) => ("unanswered", program, None),
            Self::Broken(program) => ("broken", program, None),
        };
        let command = match self {
            Self::Missing(_) | Self::Broken(_) => {
                Some(format!("npm install -g {}", program.package))
            }
            Self::Outdated(..) => Some(format!("{} update", program.executable)),
            Self::Unanswered(_) => None,
        };
        json!({"problem":problem,"program":program.executable,"found":found,
            "needed":dotted(program.minimum),"command":command})
    }
}

impl fmt::Display for NativeProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(program) => write!(
                f,
                "The program {} was not found on this computer.",
                program.executable
            ),
            Self::Outdated(program, found) => write!(
                f,
                "{} {} is too old. Version {} or newer is needed.",
                program.executable,
                dotted(*found),
                dotted(program.minimum)
            ),
            Self::Unanswered(program) => {
                write!(f, "{} did not say its version in time.", program.executable)
            }
            Self::Broken(program) => write!(f, "{} does not start.", program.executable),
        }
    }
}

#[derive(Clone, Copy)]
enum Answer {
    Version([u64; 3], Instant),
    /// Somebody asks right now. `again` holds the failure before it.
    Asking {
        again: Option<Told>,
        since: Instant,
    },
    Failed(Told, Instant),
}

type Stamp = (u64, SystemTime);
static KNOWN: Mutex<BTreeMap<PathBuf, (Stamp, Answer)>> = Mutex::new(BTreeMap::new());
static ANSWERED: Condvar = Condvar::new();

/// The version of a program, asked once for each installed file.
/// Only a good answer is kept: an updated program behind an unchanged shim is
/// then found the next time.
pub(super) fn version_of(
    file: &Path,
    minimum: [u64; 3],
    patience: Patience,
    path: &std::ffi::OsStr,
) -> Told {
    let Some(stamp) = stamp_of(file) else {
        return Told::Nonsense;
    };
    let limit = match patience {
        Patience::Look | Patience::Again => LOOK_WAIT,
        Patience::Start => START_WAIT,
    };
    let mut deadline = Instant::now() + limit;
    let mut known = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
    let mut asked = false;
    loop {
        let answer = known.get(file).filter(|(of, _)| *of == stamp);
        let fresh = |at: Instant| asked || patience == Patience::Look && at.elapsed() < ASK_AGAIN;
        let again = match answer.map(|(_, answer)| *answer) {
            Some(Answer::Version(version, at)) if version >= minimum || fresh(at) => {
                return Told::Version(version)
            }
            Some(Answer::Asking { again, since }) => {
                // It is slow, and the list must not wait for it again.
                let slow = !asked && since.elapsed() >= LOOK_WAIT;
                if patience == Patience::Look && (again.is_some() || slow) {
                    // What was wrong stays true until it answers.
                    return again.unwrap_or(Told::Nothing);
                }
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    return Told::Nothing;
                };
                known = ANSWERED
                    .wait_timeout(known, left)
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
                asked = true;
                continue;
            }
            Some(Answer::Failed(told, at)) if fresh(at) => return told,
            Some(Answer::Failed(told, _)) => Some(told),
            Some(Answer::Version(..)) | None => None,
        };
        // One who gave up here must find it slow at the next look, so the wait
        // begins with the question and not before it.
        let since = Instant::now();
        deadline = since + limit;
        known.insert(file.to_owned(), (stamp, Answer::Asking { again, since }));
        let search = crate::login_shell_environment::path_for_program(file, path);
        let path = file.to_owned();
        std::thread::spawn(move || {
            let mut told = Told::Nothing;
            for _ in 0..ATTEMPTS {
                told = ask_version(&path, &search);
                if told != Told::Nonsense {
                    break;
                }
            }
            let now = Instant::now();
            let answer = match told {
                Told::Version(version) => Answer::Version(version, now),
                failed => Answer::Failed(failed, now),
            };
            let mut known = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
            known.insert(path, (stamp, answer));
            ANSWERED.notify_all();
        });
    }
}

fn stamp_of(file: &Path) -> Option<Stamp> {
    let meta = file.metadata().ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// One installed with npm is a script that needs `node`, so it is asked with
/// the PATH it is started with later.
fn ask_version(file: &Path, search: &std::ffi::OsStr) -> Told {
    use std::io::Read;
    let child = alera_core::child_process::windowless_command(file)
        .arg("--version")
        .env("PATH", search)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return Told::Nonsense;
    };
    let deadline = Instant::now() + VERSION_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Told::Nothing;
            }
        }
    }
    let mut text = Vec::new();
    if let Some(output) = child.stdout.take() {
        let _ = output.take(4096).read_to_end(&mut text);
    }
    parse_version(&String::from_utf8_lossy(&text)).map_or(Told::Nonsense, Told::Version)
}

pub(crate) fn parse_version(text: &str) -> Option<[u64; 3]> {
    text.split_whitespace().find_map(|word| {
        let mut parts = word.split('.');
        let version = [
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.split(['-', '+']).next()?.parse().ok()?,
        ];
        Some(version)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAM: NativeProgram = NativeProgram {
        executable: "codex",
        package: "@openai/codex",
        minimum: [0, 178, 0],
    };

    #[test]
    fn each_problem_says_what_helps() {
        let old = NativeProblem::Outdated(PROGRAM, [0, 170, 2]);
        assert_eq!(
            old.details(),
            json!({"problem":"outdated","program":"codex","found":"0.170.2",
                "needed":"0.178.0","command":"codex update"})
        );
        assert_eq!(
            old.to_string(),
            "codex 0.170.2 is too old. Version 0.178.0 or newer is needed."
        );
        let missing = NativeProblem::Missing(PROGRAM).details();
        assert_eq!(missing["command"], "npm install -g @openai/codex");
        // Nothing the user could install would help.
        assert!(NativeProblem::Unanswered(PROGRAM).details()["command"].is_null());
    }

    /// Only the folders of the system. `cmd.exe` finds nothing in a PATH over
    /// 8191 characters, which a test of the whole workspace can pass.
    #[cfg(windows)]
    fn path() -> std::ffi::OsString {
        let system = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let system_paths = [
            system.join("System32"),
            system
                .join("System32")
                .join("WindowsPowerShell")
                .join("v1.0"),
        ];
        std::env::join_paths(system_paths).unwrap()
    }

    #[cfg(not(windows))]
    fn path() -> std::ffi::OsString {
        std::env::var_os("PATH").unwrap_or_default()
    }

    #[test]
    fn a_script_finds_its_interpreter_on_the_searched_path() {
        let folder = tempfile::tempdir().unwrap();
        let (own, node) = (folder.path().join("own"), folder.path().join("node"));
        for folder in [&own, &node] {
            std::fs::create_dir(folder).unwrap();
        }
        let put = |file: PathBuf, text: &str| {
            std::fs::write(&file, text).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::Permissions::from_mode(0o755);
                std::fs::set_permissions(&file, mode).unwrap();
            }
            file
        };
        let put_program = |folder: &Path, name: &str| match cfg!(windows) {
            true => put(
                folder.join(format!("{name}.cmd")),
                "@call alera-test-node\r\n",
            ),
            false => put(folder.join(name), "#!/usr/bin/env alera-test-node\n"),
        };
        let put_node = |folder: &Path| match cfg!(windows) {
            true => put(folder.join("alera-test-node.cmd"), "@echo 0.180.0\r\n"),
            false => put(folder.join("alera-test-node"), "#!/bin/sh\necho 0.180.0\n"),
        };
        let ask = |file: &Path, path: &std::ffi::OsStr| {
            version_of(file, PROGRAM.minimum, Patience::Start, path)
        };
        let short = path();
        let all = [node.clone()]
            .into_iter()
            .chain(std::env::split_paths(&short));
        let all = std::env::join_paths(all).unwrap();
        let program = put_program(&own, "codex");
        assert_eq!(ask(&program, &short), Told::Nonsense, "PATH={short:?}");
        put_node(&node);
        assert_eq!(ask(&program, &short), Told::Nonsense, "PATH={short:?}");
        assert_eq!(
            ask(&program, &all),
            Told::Version([0, 180, 0]),
            "PATH={all:?}; PATHEXT={:?}",
            std::env::var_os("PATHEXT")
        );
        // One installer puts both into the same folder.
        let beside = put_program(&node, "codex");
        assert_eq!(ask(&beside, &short), Told::Version([0, 180, 0]));
    }

    #[cfg(windows)]
    #[test]
    fn a_failure_is_asked_again_without_holding_up_the_list() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("codex.cmd");
        let ready = folder.path().join("ready");
        // The file stays the same, like the shim of a package manager.
        let script = format!("@if exist \"{0}\" type \"{0}\"\r\n", ready.display());
        std::fs::write(&program, script).unwrap();
        let path = path();
        assert_eq!(
            version_of(&program, PROGRAM.minimum, Patience::Start, &path),
            Told::Nonsense,
            "PATH={path:?}"
        );
        std::fs::write(&ready, "codex 0.178.1").unwrap();
        let before = Instant::now();
        assert_eq!(
            version_of(&program, PROGRAM.minimum, Patience::Look, &path),
            Told::Nonsense,
            "PATH={path:?}"
        );
        assert!(before.elapsed() < Duration::from_secs(1));
        assert_eq!(
            version_of(&program, PROGRAM.minimum, Patience::Start, &path),
            Told::Version([0, 178, 1]),
            "PATH={path:?}"
        );
        let newer = [0, 179, 0];
        assert_eq!(
            version_of(&program, newer, Patience::Look, &path),
            Told::Version([0, 178, 1]),
            "PATH={path:?}"
        );
        // An update leaves the shim as it is.
        std::fs::write(&ready, "0.179.0").unwrap();
        assert_eq!(
            version_of(&program, newer, Patience::Start, &path),
            Told::Version(newer),
            "PATH={path:?}"
        );
    }

    #[test]
    fn checking_again_does_not_repeat_the_last_failure() {
        use crate::management_native::{installed_program, NativeProblem};
        use alera_core::management_acp::ManagementProvider;
        let folder = tempfile::tempdir().unwrap();
        let wanted = ManagementProvider::Claude.native_program().unwrap();
        let system = match cfg!(windows) {
            true => {
                std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32")
            }
            false => "/bin".into(),
        };
        let path = std::env::join_paths([folder.path().to_owned(), system]).unwrap();
        let ask = |patience| installed_program(wanted, patience, &path);
        assert!(matches!(
            ask(Patience::Again),
            Err(NativeProblem::Missing(_))
        ));

        let program = folder.path().join(if cfg!(windows) {
            "claude.cmd"
        } else {
            "claude"
        });
        // The file stays the same, like the shim of a package manager.
        let says = folder.path().join("says");
        let script = match cfg!(windows) {
            true => format!("@type \"{}\"\r\n", says.display()),
            false => format!("#!/bin/sh\ncat '{}'\n", says.display()),
        };
        std::fs::write(&program, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&program, mode).unwrap();
        }
        std::fs::write(&says, "no version").unwrap();
        assert!(matches!(
            ask(Patience::Again),
            Err(NativeProblem::Broken(_))
        ));
        std::fs::write(&says, "0.0.1").unwrap();
        // Only a look by hand does not repeat what it was told a moment ago.
        assert!(matches!(ask(Patience::Look), Err(NativeProblem::Broken(_))));
        let old = ask(Patience::Again);
        assert!(matches!(old, Err(NativeProblem::Outdated(_, [0, 0, 1]))));
        std::fs::write(&says, "999.0.0").unwrap();
        assert_eq!(ask(Patience::Again).unwrap(), program);
    }

    #[test]
    fn a_broken_program_is_not_called_slow_while_it_is_asked_again() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("codex.cmd");
        std::fs::write(&program, "").unwrap();
        let again = Answer::Asking {
            again: Some(Told::Nonsense),
            since: Instant::now(),
        };
        let stamp = stamp_of(&program).unwrap();
        KNOWN
            .lock()
            .unwrap()
            .insert(program.clone(), (stamp, again));
        let path = std::env::var_os("PATH").unwrap();
        assert_eq!(
            version_of(&program, PROGRAM.minimum, Patience::Look, &path),
            Told::Nonsense
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_hangs_is_not_called_broken() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("codex.cmd");
        std::fs::write(&program, "@ping -n 8 127.0.0.1 >nul\r\n").unwrap();
        let path = path();
        assert_eq!(
            version_of(&program, PROGRAM.minimum, Patience::Look, &path),
            Told::Nothing,
            "PATH={path:?}"
        );
        // The next list does not wait for it again.
        let before = Instant::now();
        assert_eq!(
            version_of(&program, PROGRAM.minimum, Patience::Look, &path),
            Told::Nothing,
            "PATH={path:?}"
        );
        assert!(before.elapsed() < Duration::from_secs(1));
    }
}
