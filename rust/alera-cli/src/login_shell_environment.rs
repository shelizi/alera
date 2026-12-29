use std::collections::BTreeMap;
use std::env;
use std::ffi::{OsStr, OsString};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use alera_core::child_process::windowless_async_command;
use tokio::process::Command;
use tokio::sync::{watch, RwLock};
use tokio::time::{timeout, timeout_at, Duration, Instant};

const SHELL_PATH_HYDRATION_DELIMITER: &str = "__ALERA_SHELL_PATH__";
const SHELL_ENVIRONMENT_HYDRATION_DELIMITER: &str = "__ALERA_SHELL_ENV__";

/// How long somebody waits for the shell, counted from when it was asked.
const SHELL_WAIT: Duration = Duration::from_secs(10);
/// A slow profile goes on in the background, so its answer is there later.
const SHELL_LIMIT: Duration = Duration::from_secs(60);
/// After a failure that took long. Until then nobody waits for it again.
const SHELL_REST: Duration = Duration::from_secs(5 * 60);

type Variables = BTreeMap<String, String>;

/// What the login shell of the user exports, asked once and kept.
///
/// A GUI launch inherits none of the user's rc-file exports, so a host-side
/// lookup of something like `CCS_DIR` or `ANTHROPIC_API_KEY` would disagree
/// with what the same tool sees inside a terminal tab, where the shell sources
/// those files itself. Values may be secrets: they are held in memory only and
/// must never be logged or persisted.
///
/// Only a good answer is kept, so a failure never replaces an earlier one.
struct LoginShell {
    path: RwLock<Option<Vec<String>>>,
    variables: RwLock<Option<Variables>>,
    probe: Mutex<Probe>,
    wait: Duration,
    limit: Duration,
    rest: Duration,
}

#[derive(Default)]
struct Probe {
    /// Since when it is asked. The channel says whether it answered and
    /// closes without a word when the task is gone.
    running: Option<(Instant, watch::Receiver<Option<bool>>)>,
    gave_up: Option<Instant>,
}

static LOGIN_SHELL: LoginShell = LoginShell::new(SHELL_WAIT, SHELL_LIMIT, SHELL_REST);

/// The PATH and, when the shell could tell them, all variables.
#[derive(Default)]
struct ShellAnswer {
    path: Vec<String>,
    variables: Variables,
}

impl LoginShell {
    const fn new(wait: Duration, limit: Duration, rest: Duration) -> Self {
        Self {
            path: RwLock::const_new(None),
            variables: RwLock::const_new(None),
            probe: Mutex::new(Probe {
                running: None,
                gave_up: None,
            }),
            wait,
            limit,
            rest,
        }
    }

    /// Asks the shell unless it is being asked already, and waits a limited
    /// time. False without a new answer.
    async fn ask<F>(&'static self, force: bool, shell: impl FnOnce() -> F) -> bool
    where
        F: Future<Output = ShellAnswer> + Send + 'static,
    {
        let (since, mut done) = {
            let mut probe = self.probe.lock().unwrap_or_else(|p| p.into_inner());
            let running = probe.running.clone();
            match running.filter(|(_, done)| done.has_changed().is_ok()) {
                Some(running) => running,
                None => {
                    let rests = |at: Instant| at.elapsed() < self.rest;
                    if !force && probe.gave_up.is_some_and(rests) {
                        return false;
                    }
                    let (told, done) = watch::channel(None);
                    let running = (Instant::now(), done);
                    probe.running = Some(running.clone());
                    let asked = shell();
                    tokio::spawn(async move { self.take(asked, told).await });
                    running
                }
            }
        };
        let answered = done.wait_for(Option::is_some);
        let answered = timeout_at(since + self.wait, answered).await;
        matches!(answered, Ok(Ok(answered)) if *answered == Some(true))
    }

    async fn take(
        &self,
        asked: impl Future<Output = ShellAnswer>,
        told: watch::Sender<Option<bool>>,
    ) {
        let since = Instant::now();
        let answer = timeout(self.limit, asked).await.unwrap_or_default();
        let found = !answer.path.is_empty();
        if found {
            *self.path.write().await = Some(answer.path);
        }
        if !answer.variables.is_empty() {
            *self.variables.write().await = Some(answer.variables);
        }
        let took = since.elapsed();
        if !found {
            tracing::warn!("the login shell did not tell its PATH, after {took:?}");
        } else if took >= self.wait {
            tracing::warn!("the login shell took {took:?} to tell its PATH");
        }
        let mut probe = self.probe.lock().unwrap_or_else(|p| p.into_inner());
        // One that failed at once costs nothing to ask again.
        probe.gave_up = (!found && took >= self.wait).then(Instant::now);
        probe.running = None;
        let _ = told.send(Some(found));
    }

    fn is_asked(&self) -> bool {
        let probe = self.probe.lock().unwrap_or_else(|p| p.into_inner());
        let running = probe.running.as_ref();
        running.is_some_and(|(_, done)| done.has_changed().is_ok())
    }
}

/// Whether the shell is still being asked for the PATH, so a tool that is
/// missing now may be found in a moment.
pub(crate) fn login_shell_is_asked() -> bool {
    LOGIN_SHELL.is_asked()
}

/// PATH entries as seen by the user's login shell, resolved once and cached.
///
/// GUI launches (macOS `launchd`, desktop `.desktop` entries) start the app with
/// a minimal PATH that omits Homebrew and other user-installed prefixes, so any
/// tool the host spawns by bare name would otherwise be unresolvable.
pub(crate) async fn login_shell_path_segments() -> Option<Vec<String>> {
    resolve_login_shell_path().await
}

/// Variables as seen by the user's login shell, resolved once and cached.
pub(crate) async fn login_shell_variables() -> Option<BTreeMap<String, String>> {
    resolve_login_shell_variables().await
}

/// Login-shell variables with explicit process values taking precedence.
///
/// Unlike [`login_shell_command_environment`], this never returns `None`: on
/// Windows or after a failed shell probe, callers still receive the process
/// environment. It is intended for host-side lookups that need one coherent
/// snapshot without repeatedly probing a cold shell cache.
pub(crate) async fn login_shell_variables_with_process_overrides() -> BTreeMap<String, String> {
    let mut variables = login_shell_variables().await.unwrap_or_default();
    variables.extend(env::vars());
    variables
}

/// Re-probe the user's login shell, replacing both caches, and report how many
/// PATH entries and variables the refresh produced. Lets a tool installed or a
/// variable exported mid-session take effect without restarting the host.
///
/// Best-effort: a failed probe leaves the previous values in place and reports
/// their sizes. Both caches refresh together because PATH is read out of the
/// same probe, so refreshing one alone would re-derive it from the other's
/// stale values.
pub(crate) async fn reload_login_shell_environment() -> (usize, usize) {
    if !cfg!(windows) {
        if let Some(shell) = pick_user_shell() {
            LOGIN_SHELL.ask(true, || ask_shell(shell)).await;
        }
    }
    let path = LOGIN_SHELL.path.read().await.as_ref().map_or(0, Vec::len);
    let variables = LOGIN_SHELL.variables.read().await;
    (path, variables.as_ref().map_or(0, BTreeMap::len))
}

async fn resolve_login_shell_path() -> Option<Vec<String>> {
    if cfg!(windows) {
        return None;
    }
    if let Some(known) = LOGIN_SHELL.path.read().await.as_ref() {
        return Some(known.clone());
    }
    let shell = pick_user_shell()?;
    LOGIN_SHELL.ask(false, || ask_shell(shell)).await;
    LOGIN_SHELL.path.read().await.clone()
}

async fn resolve_login_shell_variables() -> Option<Variables> {
    if cfg!(windows) {
        return None;
    }
    if let Some(known) = LOGIN_SHELL.variables.read().await.as_ref() {
        return Some(known.clone());
    }
    let shell = pick_user_shell()?;
    LOGIN_SHELL.ask(false, || ask_shell(shell)).await;
    LOGIN_SHELL.variables.read().await.clone()
}

/// The full environment already carries PATH, which saves a second start of
/// the shell. PATH alone is the fallback for a shell whose `env` has neither
/// `-0` nor usable output.
async fn ask_shell(shell: String) -> ShellAnswer {
    let variables = hydrate_shell_variables(&shell).await.unwrap_or_default();
    let path = variables.get("PATH").map(|path| split_path_segments(path));
    let path = match path.filter(|segments| !segments.is_empty()) {
        Some(segments) => segments,
        None => hydrate_shell_path(&shell).await.unwrap_or_default(),
    };
    ShellAnswer { path, variables }
}

/// One variable as the user's shell would see it.
///
/// The process environment wins: a value set explicitly for the host is a
/// deliberate override, and on Windows it is the only source there is.
pub(crate) async fn login_shell_variable(name: &str) -> Option<String> {
    if let Some(value) = env::var(name).ok().filter(|value| !value.is_empty()) {
        return Some(value);
    }
    login_shell_variables()
        .await?
        .get(name)
        .filter(|value| !value.is_empty())
        .cloned()
}

/// The environment a host-spawned tool should run with: the process
/// environment with the login shell's exports filling the gaps, and its PATH
/// merged in front.
pub(crate) async fn login_shell_command_environment() -> Option<BTreeMap<String, String>> {
    let mut environment = login_shell_variables().await?;
    environment.extend(env::vars());
    let merged = merged_path_value(
        environment.get("PATH").map(String::as_str),
        &login_shell_path_segments().await.unwrap_or_default(),
    );
    if let Some(path) = merged {
        environment.insert("PATH".to_string(), path);
    }
    Some(environment)
}

/// Login-shell PATH merged ahead of `existing`, or `None` when nothing changes.
pub(crate) async fn login_shell_merged_path(existing: Option<&str>) -> Option<String> {
    let segments = login_shell_path_segments().await?;
    merged_path_value(existing, &segments)
}

/// Give `command` the login-shell PATH so tools installed under a user prefix
/// (Homebrew, `~/.local/bin`, version managers) resolve by bare name.
pub(crate) async fn apply_login_shell_path(command: &mut Command) {
    let inherited = env::var("PATH").ok();
    if let Some(path) = login_shell_merged_path(inherited.as_deref()).await {
        command.env("PATH", path);
    }
}

/// Give `command` everything the user's login shell exports, PATH included,
/// with `overrides` applied last so a per-call value always wins.
///
/// A superset of [`apply_login_shell_path`]: use it wherever the spawned tool
/// reads its own configuration from the environment rather than only needing
/// to be found on disk.
pub(crate) async fn apply_login_shell_environment(
    command: &mut Command,
    overrides: &BTreeMap<String, String>,
) {
    if let Some(environment) = login_shell_variables().await {
        for (key, value) in environment {
            if env::var_os(&key).is_none() && !overrides.contains_key(&key) {
                command.env(key, value);
            }
        }
    }
    apply_login_shell_path(command).await;
    command.envs(overrides);
}

/// Where the common installers put their programs. The shell of the user comes
/// first: these help when it did not answer, or knows a program only by an
/// alias, as the local installation of Claude Code does.
fn installer_folders(home: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = [
        ".local/bin",
        ".claude/local",
        ".volta/bin",
        ".bun/bin",
        ".npm-global/bin",
        ".asdf/shims",
        ".local/share/mise/shims",
        "Library/pnpm",
        ".local/share/pnpm",
    ]
    .iter()
    .map(|folder| home.join(folder))
    .collect();
    folders.push("/opt/homebrew/bin".into());
    folders.push("/usr/local/bin".into());
    let versions = std::fs::read_dir(home.join(".nvm/versions/node"));
    let mut versions: Vec<_> = versions
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let number = crate::management_native::parse_version(name.strip_prefix('v')?)?;
            Some((number, entry.path().join("bin")))
        })
        .collect();
    versions.sort_by(|a, b| b.cmp(a));
    folders.extend(versions.into_iter().map(|(_, folder)| folder));
    folders.retain(|folder| folder.is_dir());
    folders
}

/// Where the installers of Node.js, npm and Claude Code put programs on
/// Windows. A Host that runs does not learn of a PATH that they changed.
fn windows_installer_folders(home: &Path, programs: Option<OsString>) -> Vec<PathBuf> {
    let programs = programs.map(|programs| PathBuf::from(programs).join("nodejs"));
    let mut folders = vec![home.join(".local/bin"), home.join("AppData/Roaming/npm")];
    folders.extend(programs);
    folders.retain(|folder| folder.is_dir());
    folders
}

/// The folders for programs of the user on Windows, where no shell is asked.
pub(crate) fn windows_program_search_path() -> OsString {
    let inherited = env::var_os("PATH").unwrap_or_default();
    let home = crate::user_home::home_dir();
    joined(
        &inherited,
        home.map(|home| windows_installer_folders(&home, env::var_os("ProgramFiles")))
            .unwrap_or_default(),
    )
}

fn joined(path: &OsStr, more: Vec<PathBuf>) -> OsString {
    let mut folders: Vec<_> = env::split_paths(path)
        .filter(|folder| !folder.as_os_str().is_empty())
        .collect();
    for folder in more {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    env::join_paths(folders).unwrap_or_else(|_| path.to_owned())
}

/// Every folder in which a program of the user may be. A Host started from the
/// desktop does not have the PATH of the person's shell.
pub(crate) async fn program_search_path() -> OsString {
    if cfg!(windows) {
        return windows_program_search_path();
    }
    let inherited = env::var_os("PATH").unwrap_or_default();
    let shell = login_shell_path_segments().await.unwrap_or_default();
    let path = joined(
        OsStr::new(&shell.join(":")),
        env::split_paths(&inherited).collect(),
    );
    let home = crate::user_home::home_dir();
    joined(
        &path,
        home.map(|home| installer_folders(&home))
            .unwrap_or_default(),
    )
}

/// The PATH a program runs with. A script often needs its interpreter, such as
/// `node`, which its installer put beside it.
pub(crate) fn path_for_program(program: &Path, search: &OsStr) -> OsString {
    let beside = program.parent().map(Path::to_owned);
    joined(search, beside.into_iter().collect())
}

/// Lets an Agent find what it could find in a terminal.
pub(crate) async fn apply_program_path(command: &mut Command, program: &Path) {
    let search = program_search_path().await;
    command.env("PATH", path_for_program(program, &search));
}

pub(crate) async fn setup_command_environment() -> Vec<(String, String)> {
    let mut environment = env::vars().collect::<Vec<_>>();
    if cfg!(windows) {
        return environment;
    }
    if let Some(segments) = login_shell_path_segments().await {
        merge_path_segments(&mut environment, &segments);
    }
    environment
}

pub(crate) fn pick_user_shell() -> Option<String> {
    let shell = env::var("SHELL").ok().map(|value| value.trim().to_string());
    if let Some(shell) = shell.filter(|value| !value.is_empty()) {
        return Some(shell);
    }
    if cfg!(target_os = "macos") {
        Some("/bin/zsh".to_string())
    } else {
        Some("/bin/bash".to_string())
    }
}

/// A profile that asks something gets no answer, and one that hangs is ended
/// together with the question.
async fn shell_output(shell: &str, command: &str) -> Option<std::process::Output> {
    let mut process = windowless_async_command(shell);
    process
        .args(["-ilc", command])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    process.output().await.ok()
}

async fn hydrate_shell_path(shell: &str) -> Option<Vec<String>> {
    let command = format!(
        "printf '%s' '{delimiter}'; printf '%s' \"$PATH\"; printf '%s' '{delimiter}'",
        delimiter = SHELL_PATH_HYDRATION_DELIMITER,
    );
    let output = shell_output(shell, &command).await?;
    let segments = parse_hydrated_shell_path(&output.stdout);
    if segments.is_empty() {
        None
    } else {
        Some(segments)
    }
}

async fn hydrate_shell_variables(shell: &str) -> Option<BTreeMap<String, String>> {
    let command = format!(
        "printf '%s' '{delimiter}'; /usr/bin/env -0; printf '%s' '{delimiter}'",
        delimiter = SHELL_ENVIRONMENT_HYDRATION_DELIMITER,
    );
    let output = shell_output(shell, &command).await?;
    let variables = parse_hydrated_shell_variables(&output.stdout);
    if variables.is_empty() {
        None
    } else {
        Some(variables)
    }
}

fn parse_hydrated_shell_variables(stdout: &[u8]) -> BTreeMap<String, String> {
    let Some(region) = delimited_region(stdout, SHELL_ENVIRONMENT_HYDRATION_DELIMITER) else {
        return BTreeMap::new();
    };
    // `env -0` is the reliable form, because a value may itself contain a
    // newline. BusyBox has no `-0` and prints newline-separated entries, so a
    // region without any NUL is parsed that way instead.
    let separator = if region.contains(&0) { 0 } else { b'\n' };
    region
        .split(|byte| *byte == separator)
        .filter_map(|entry| {
            let entry = String::from_utf8_lossy(entry);
            let (name, value) = entry.split_once('=')?;
            (!name.is_empty()).then(|| (name.to_string(), value.to_string()))
        })
        .collect()
}

fn delimited_region<'a>(stdout: &'a [u8], delimiter: &str) -> Option<&'a [u8]> {
    let marker = delimiter.as_bytes();
    let start = stdout
        .windows(marker.len())
        .position(|window| window == marker)?
        + marker.len();
    let end = stdout[start..]
        .windows(marker.len())
        .position(|window| window == marker)?;
    Some(&stdout[start..start + end])
}

fn parse_hydrated_shell_path(stdout: &[u8]) -> Vec<String> {
    let cleaned = String::from_utf8_lossy(stdout);
    let Some(first) = cleaned.find(SHELL_PATH_HYDRATION_DELIMITER) else {
        return Vec::new();
    };
    let start = first + SHELL_PATH_HYDRATION_DELIMITER.len();
    let Some(second) = cleaned[start..].find(SHELL_PATH_HYDRATION_DELIMITER) else {
        return Vec::new();
    };
    split_path_segments(&cleaned[start..start + second])
}

pub(crate) fn merge_path_segments(
    environment: &mut Vec<(String, String)>,
    shell_segments: &[String],
) {
    let existing = environment
        .iter()
        .position(|(key, _)| key == "PATH")
        .and_then(|index| {
            environment
                .get(index)
                .map(|(_, value)| (index, value.clone()))
        });
    let merged = merged_path_value(
        existing.as_ref().map(|(_, value)| value.as_str()),
        shell_segments,
    );
    let Some(value) = merged else {
        return;
    };
    if let Some((index, _)) = existing {
        environment[index].1 = value;
    } else {
        environment.push(("PATH".to_string(), value));
    }
}

fn merged_path_value(existing: Option<&str>, shell_segments: &[String]) -> Option<String> {
    let existing_segments = existing.map(split_path_segments).unwrap_or_default();
    let mut merged = Vec::<String>::new();
    for segment in shell_segments.iter().chain(existing_segments.iter()) {
        if !segment.is_empty() && !merged.iter().any(|value| value == segment) {
            merged.push(segment.clone());
        }
    }
    if merged.is_empty() {
        return None;
    }
    Some(merged.join(":"))
}

fn split_path_segments(value: &str) -> Vec<String> {
    value
        .split(':')
        .filter(|segment| !segment.is_empty())
        .map(ToString::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(path: &str) -> ShellAnswer {
        ShellAnswer {
            path: vec![path.to_owned()],
            variables: BTreeMap::new(),
        }
    }

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn shell() -> &'static LoginShell {
        Box::leak(Box::new(LoginShell::new(MS(200), MS(1500), MS(600))))
    }

    #[tokio::test]
    async fn a_slow_profile_is_waited_for_once_and_still_answers() {
        let shell = shell();
        let slow = |path| async move {
            tokio::time::sleep(MS(1000)).await;
            answer(path)
        };
        assert!(!shell.ask(false, || slow("/first")).await);
        // The other Agents that are looked for do not wait again.
        let start = Instant::now();
        for _ in 0..6 {
            assert!(!shell.ask(false, || slow("/second")).await);
        }
        assert!(start.elapsed() < MS(150));
        assert!(shell.is_asked());
        while shell.is_asked() {
            tokio::time::sleep(MS(20)).await;
        }
        assert_eq!(
            shell.path.read().await.as_deref(),
            Some(&["/first".to_owned()][..])
        );
    }

    #[tokio::test]
    async fn a_profile_that_hangs_is_given_up_and_asked_again_later() {
        let shell = shell();
        let hangs = std::future::pending::<ShellAnswer>;
        assert!(!shell.ask(false, hangs).await);
        while shell.is_asked() {
            tokio::time::sleep(MS(20)).await;
        }
        assert!(!shell.ask(false, || async { answer("/soon") }).await);
        assert!(shell.path.read().await.is_none());
        tokio::time::sleep(MS(700)).await;
        assert!(shell.ask(false, || async { answer("/later") }).await);
        // The user can ask for it at any time.
        assert!(shell.ask(true, || async { answer("/asked") }).await);
    }

    #[tokio::test]
    async fn a_failure_at_once_is_tried_with_the_next_look() {
        let shell = shell();
        assert!(!shell.ask(false, || async { ShellAnswer::default() }).await);
        assert!(shell.ask(false, || async { answer("/bin") }).await);
        // A later failure does not take away what is known.
        assert!(!shell.ask(true, || async { ShellAnswer::default() }).await);
        assert!(shell.path.read().await.is_some());
    }

    #[test]
    fn programs_are_looked_for_where_installers_put_them() {
        let home = tempfile::tempdir().unwrap();
        for folder in [
            ".claude/local",
            ".local/bin",
            ".nvm/versions/node/v9.0.0/bin",
            ".nvm/versions/node/v22.1.0/bin",
            ".nvm/versions/node/system/bin",
        ] {
            std::fs::create_dir_all(home.path().join(folder)).unwrap();
        }
        let found = installer_folders(home.path());
        let mine: Vec<_> = found
            .iter()
            .filter_map(|folder| folder.strip_prefix(home.path()).ok())
            .collect();
        assert_eq!(
            mine,
            [
                Path::new(".local/bin"),
                Path::new(".claude/local"),
                Path::new(".nvm/versions/node/v22.1.0/bin"),
                Path::new(".nvm/versions/node/v9.0.0/bin"),
            ]
        );
        // What the user chose in the shell comes first, and nothing twice.
        let shell = env::join_paths([home.path().join("own"), found[1].clone()]).unwrap();
        let all: Vec<_> = env::split_paths(&joined(&shell, found.clone())).collect();
        assert_eq!(
            all[..3],
            [home.path().join("own"), found[1].clone(), found[0].clone()]
        );
    }

    #[test]
    fn windows_finds_what_was_installed_after_the_host_started() {
        let home = tempfile::tempdir().unwrap();
        let programs = home.path().join("programs");
        assert!(windows_installer_folders(home.path(), Some(programs.clone().into())).is_empty());
        let folders = [
            home.path().join(".local/bin"),
            home.path().join("AppData/Roaming/npm"),
            programs.join("nodejs"),
        ];
        for folder in &folders {
            std::fs::create_dir_all(folder).unwrap();
        }
        assert_eq!(
            windows_installer_folders(home.path(), Some(programs.into())),
            folders
        );
    }

    #[test]
    fn parse_hydrated_shell_variables_reads_nul_separated_entries() {
        let stdout =
            b"rc noise__ALERA_SHELL_ENV__CCS_DIR=/home/user/.ccs\0PATH=/opt/bin\0__ALERA_SHELL_ENV__";

        let variables = parse_hydrated_shell_variables(stdout);

        assert_eq!(variables["CCS_DIR"], "/home/user/.ccs");
        assert_eq!(variables["PATH"], "/opt/bin");
        assert_eq!(variables.len(), 2);
    }

    #[test]
    fn parse_hydrated_shell_variables_keeps_newlines_inside_values() {
        let stdout = b"__ALERA_SHELL_ENV__KEY=line one\nline two\0OTHER=x\0__ALERA_SHELL_ENV__";

        let variables = parse_hydrated_shell_variables(stdout);

        assert_eq!(variables["KEY"], "line one\nline two");
        assert_eq!(variables["OTHER"], "x");
    }

    #[test]
    fn parse_hydrated_shell_variables_falls_back_to_newlines_without_nul_support() {
        let stdout =
            b"__ALERA_SHELL_ENV__CCS_DIR=/home/user/.ccs\nHOME=/home/user\n__ALERA_SHELL_ENV__";

        let variables = parse_hydrated_shell_variables(stdout);

        assert_eq!(variables["CCS_DIR"], "/home/user/.ccs");
        assert_eq!(variables["HOME"], "/home/user");
    }

    #[test]
    fn parse_hydrated_shell_variables_ignores_unmarked_output() {
        assert!(parse_hydrated_shell_variables(b"CCS_DIR=/nope").is_empty());
        assert!(parse_hydrated_shell_variables(b"__ALERA_SHELL_ENV__CCS_DIR=/nope").is_empty());
    }

    #[test]
    fn parse_hydrated_shell_path_extracts_marked_segments() {
        let stdout = b"noise__ALERA_SHELL_PATH__/shell/bin:/usr/bin__ALERA_SHELL_PATH__";

        assert_eq!(
            parse_hydrated_shell_path(stdout),
            vec!["/shell/bin".to_string(), "/usr/bin".to_string()]
        );
    }

    #[test]
    fn merge_path_segments_prepends_shell_path_without_duplicates() {
        let mut environment = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];

        merge_path_segments(
            &mut environment,
            &["/custom/bin".to_string(), "/usr/bin".to_string()],
        );

        assert_eq!(environment[0].1, "/custom/bin:/usr/bin:/bin");
    }

    #[test]
    fn merge_path_segments_adds_path_when_missing() {
        let mut environment = vec![("HOME".to_string(), "/home/user".to_string())];

        merge_path_segments(&mut environment, &["/custom/bin".to_string()]);

        assert_eq!(
            environment[1],
            ("PATH".to_string(), "/custom/bin".to_string())
        );
    }

    #[test]
    fn merged_path_value_puts_login_segments_ahead_of_the_inherited_path() {
        let merged = merged_path_value(
            Some("/usr/bin:/bin:/usr/sbin:/sbin"),
            &[
                "/opt/homebrew/bin".to_string(),
                "/usr/local/bin".to_string(),
                "/usr/bin".to_string(),
            ],
        );

        assert_eq!(
            merged.unwrap(),
            "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
        );
    }

    #[test]
    fn merged_path_value_is_none_without_any_segments() {
        assert_eq!(merged_path_value(None, &[]), None);
    }
}
