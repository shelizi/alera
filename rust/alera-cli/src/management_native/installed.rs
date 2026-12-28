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

const VERSION_TIMEOUT: Duration = Duration::from_secs(10);
/// A busy computer is slow to start a program, so one bad answer says little.
const ATTEMPTS: usize = 2;
/// How long a failure is told before the program is asked again.
const ASK_AGAIN: Duration = Duration::from_secs(10);

/// How long to wait for a program that did not say its version yet.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Patience {
    /// The server waits for a list of Agents, and asks for it again.
    Look,
    /// An Agent is about to start.
    Start,
}

/// Why the vendor program cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NativeProblem {
    Missing(NativeProgram),
    Outdated(NativeProgram, [u64; 3]),
    /// It did not say its version. Asked again without the user.
    Unanswered(NativeProgram),
}

fn dotted([major, minor, patch]: [u64; 3]) -> String {
    format!("{major}.{minor}.{patch}")
}

impl NativeProblem {
    /// The clients put it into the words of the user.
    pub(crate) fn details(self) -> Value {
        let (problem, program, found) = match self {
            Self::Missing(program) => ("missing", program, None),
            Self::Outdated(program, found) => ("outdated", program, Some(dotted(found))),
            Self::Unanswered(program) => ("unanswered", program, None),
        };
        let command = match self {
            Self::Missing(_) => Some(format!("npm install -g {}", program.package)),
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
            Self::Unanswered(program) => write!(
                f,
                "{} did not say its version in time.",
                program.executable
            ),
        }
    }
}

#[derive(Clone, Copy)]
enum Answer {
    Version([u64; 3], Instant),
    /// Somebody asks right now. `again` after a failure.
    Asking {
        again: bool,
    },
    Failed(Instant),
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
) -> Option<[u64; 3]> {
    let meta = file.metadata().ok()?;
    let stamp = (meta.len(), meta.modified().ok()?);
    let limit = match patience {
        Patience::Look => Duration::from_secs(3),
        Patience::Start => VERSION_TIMEOUT * ATTEMPTS as u32 + Duration::from_secs(1),
    };
    let deadline = Instant::now() + limit;
    let mut known = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
    let mut asked = false;
    loop {
        let answer = known.get(file).filter(|(of, _)| *of == stamp);
        let fresh = |at: Instant| asked || patience == Patience::Look && at.elapsed() < ASK_AGAIN;
        let again = match answer.map(|(_, answer)| *answer) {
            Some(Answer::Version(version, at)) if version >= minimum || fresh(at) => {
                return Some(version)
            }
            Some(Answer::Asking { again }) => {
                // It was slow before, and the list must not wait for it again.
                if again && patience == Patience::Look {
                    return None;
                }
                let left = deadline.checked_duration_since(Instant::now())?;
                known = ANSWERED
                    .wait_timeout(known, left)
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
                asked = true;
                continue;
            }
            Some(Answer::Failed(at)) if fresh(at) => return None,
            Some(Answer::Failed(_)) => true,
            Some(Answer::Version(..)) | None => false,
        };
        known.insert(file.to_owned(), (stamp, Answer::Asking { again }));
        let path = file.to_owned();
        std::thread::spawn(move || {
            let version = (0..ATTEMPTS).find_map(|_| ask_version(&path));
            let now = Instant::now();
            let answer = version.map_or(Answer::Failed(now), |version| Answer::Version(version, now));
            let mut known = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
            known.insert(path, (stamp, answer));
            ANSWERED.notify_all();
        });
    }
}

fn ask_version(file: &Path) -> Option<[u64; 3]> {
    use std::io::Read;
    let mut child = alera_core::child_process::windowless_command(file)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + VERSION_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut text = Vec::new();
    child
        .stdout
        .take()?
        .take(4096)
        .read_to_end(&mut text)
        .ok()?;
    parse_version(&String::from_utf8_lossy(&text))
}

pub(super) fn parse_version(text: &str) -> Option<[u64; 3]> {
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

    #[cfg(windows)]
    #[test]
    fn a_failure_is_asked_again_without_holding_up_the_list() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("codex.cmd");
        let ready = folder.path().join("ready");
        // The file stays the same, like the shim of a package manager.
        let script = format!("@if exist \"{0}\" type \"{0}\"\r\n", ready.display());
        std::fs::write(&program, script).unwrap();
        assert_eq!(version_of(&program, PROGRAM.minimum, Patience::Start), None);
        std::fs::write(&ready, "codex 0.178.1").unwrap();
        let before = Instant::now();
        assert_eq!(version_of(&program, PROGRAM.minimum, Patience::Look), None);
        assert!(before.elapsed() < Duration::from_secs(1));
        assert_eq!(version_of(&program, PROGRAM.minimum, Patience::Start), Some([0, 178, 1]));
        let newer = [0, 179, 0];
        assert_eq!(version_of(&program, newer, Patience::Look), Some([0, 178, 1]));
        // An update leaves the shim as it is.
        std::fs::write(&ready, "0.179.0").unwrap();
        assert_eq!(version_of(&program, newer, Patience::Start), Some(newer));
    }
}
