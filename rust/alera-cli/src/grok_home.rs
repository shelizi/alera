use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn environment_value<'a>(environment: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    environment
        .iter()
        .find(|(key, _)| {
            if cfg!(windows) {
                key.eq_ignore_ascii_case(name)
            } else {
                key.as_str() == name
            }
        })
        .map(|(_, value)| value.as_str())
        .filter(|value| !value.trim().is_empty())
}

fn expanded_home_path(value: &str, home: &Path) -> PathBuf {
    let value = value.trim();
    match value {
        "~" => home.to_path_buf(),
        _ => value
            .strip_prefix("~/")
            .or_else(|| value.strip_prefix("~\\"))
            .map(|suffix| home.join(suffix))
            .unwrap_or_else(|| PathBuf::from(value)),
    }
}

pub(crate) fn configured_or_default_home(
    environment: &BTreeMap<String, String>,
    home: &Path,
) -> PathBuf {
    environment_value(environment, "GROK_HOME")
        .map(|value| expanded_home_path(value, home))
        .unwrap_or_else(|| home.join(".grok"))
}

pub(crate) fn resolve_grok_home_for_environment(
    configured_executable: Option<&Path>,
    environment: &BTreeMap<String, String>,
) -> Option<PathBuf> {
    #[cfg(test)]
    {
        let _ = environment;
        Some(resolve_grok_home(
            configured_executable,
            &BTreeMap::new(),
            Path::new("fixture-home"),
        ))
    }
    #[cfg(not(test))]
    {
        let home = crate::user_home::home_dir()?;
        Some(resolve_grok_home(configured_executable, environment, &home))
    }
}

fn portable_home_for_launcher(
    launcher: &Path,
    environment: &BTreeMap<String, String>,
) -> Option<PathBuf> {
    crate::terminal_host::server::portable_grok_home_for_launcher(launcher, environment)
}

fn path_launchers(environment: &BTreeMap<String, String>) -> Vec<PathBuf> {
    let Some(path) = environment_value(environment, "PATH") else {
        return Vec::new();
    };
    let extensions = if cfg!(windows) {
        environment_value(environment, "PATHEXT")
            .unwrap_or(".COM;.EXE;.BAT;.CMD")
            .split(';')
            .filter(|extension| {
                matches!(
                    extension.to_ascii_lowercase().as_str(),
                    ".exe" | ".bat" | ".cmd"
                )
            })
            .map(str::to_owned)
            .collect::<Vec<_>>()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(path)
        .filter(|directory| directory.is_absolute())
        .flat_map(|directory| {
            extensions
                .iter()
                .map(move |extension| directory.join(format!("grok{extension}")))
        })
        .filter(|candidate| candidate.is_file())
        .map(|candidate| dunce::canonicalize(&candidate).unwrap_or(candidate))
        .collect()
}

/// Returns every Grok home Alera may run, plus the conventional home so stale
/// managed hooks are reconciled when an installation changes.
#[cfg(any(windows, not(test)))]
pub(crate) fn resolve_grok_homes(
    configured_executable: Option<&Path>,
    environment: &BTreeMap<String, String>,
    home: &Path,
) -> Vec<PathBuf> {
    let mut homes = Vec::new();
    let configured_home = environment_value(environment, "GROK_HOME");
    if let Some(configured_home) = configured_home {
        homes.push(expanded_home_path(configured_home, home));
    }
    let launchers = configured_executable
        .filter(|launcher| is_grok_launcher(launcher))
        .map(Path::to_path_buf)
        .into_iter()
        .chain(path_launchers(environment).into_iter().take(1));
    let mut has_nonportable_launcher = false;
    for launcher in launchers {
        if let Some(portable_home) = portable_home_for_launcher(&launcher, environment) {
            homes.push(portable_home);
        } else if is_grok_launcher(&launcher) {
            has_nonportable_launcher = true;
        }
    }
    if configured_home.is_none() && (has_nonportable_launcher || homes.is_empty()) {
        homes.push(home.join(".grok"));
    }
    let mut unique = Vec::with_capacity(homes.len());
    for candidate in homes {
        let normalized = dunce::canonicalize(&candidate).unwrap_or(candidate);
        if !unique
            .iter()
            .any(|existing: &PathBuf| existing == &normalized)
        {
            unique.push(normalized);
        }
    }
    unique
}

fn is_grok_launcher(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "grok" | "grok.exe" | "grok.cmd" | "grok.bat") && path.is_file()
}

/// Resolves the home used by the configured Grok executable, falling back to
/// the first PATH executable and then the user's conventional home.
pub(crate) fn resolve_grok_home(
    configured_executable: Option<&Path>,
    environment: &BTreeMap<String, String>,
    home: &Path,
) -> PathBuf {
    if let Some(configured_home) = environment_value(environment, "GROK_HOME") {
        return expanded_home_path(configured_home, home);
    }
    let launcher = configured_executable
        .filter(|launcher| is_grok_launcher(launcher))
        .map(Path::to_path_buf)
        .or_else(|| path_launchers(environment).into_iter().next());
    if let Some(launcher) = launcher {
        if let Some(portable_home) = portable_home_for_launcher(&launcher, environment) {
            return portable_home;
        }
    }
    home.join(".grok")
}

pub(crate) async fn resolve_grok_home_for_host(
    configured_executable: Option<&Path>,
) -> Option<PathBuf> {
    #[cfg(test)]
    {
        Some(resolve_grok_home(
            configured_executable,
            &BTreeMap::new(),
            Path::new("fixture-home"),
        ))
    }
    #[cfg(not(test))]
    {
        let home = crate::user_home::home_dir()?;
        let path = crate::login_shell_environment::program_search_path()
            .await
            .to_string_lossy()
            .into_owned();
        let mut environment = BTreeMap::from([("PATH".to_string(), path)]);
        if let Some(value) = crate::login_shell_environment::login_shell_variable("GROK_HOME").await
        {
            environment.insert("GROK_HOME".to_string(), value);
        }
        if let Some(value) = std::env::var_os("PATHEXT") {
            environment.insert("PATHEXT".to_string(), value.to_string_lossy().into_owned());
        }
        Some(resolve_grok_home(
            configured_executable,
            &environment,
            &home,
        ))
    }
}

pub(crate) async fn resolve_grok_installation_root_for_host(
    configured_executable: Option<&Path>,
) -> Option<PathBuf> {
    #[cfg(test)]
    {
        let _ = configured_executable;
        None
    }
    #[cfg(not(test))]
    {
        let mut environment = std::env::vars().collect::<BTreeMap<_, _>>();
        environment.insert(
            "PATH".to_string(),
            crate::login_shell_environment::program_search_path()
                .await
                .to_string_lossy()
                .into_owned(),
        );
        if let Some(value) = crate::login_shell_environment::login_shell_variable("GROK_HOME").await
        {
            environment.insert("GROK_HOME".to_string(), value);
        }
        if let Some(value) = std::env::var_os("PATHEXT") {
            environment.insert("PATHEXT".to_string(), value.to_string_lossy().into_owned());
        }
        let launcher = configured_executable
            .filter(|launcher| is_grok_launcher(launcher))
            .map(Path::to_path_buf)
            .or_else(|| path_launchers(&environment).into_iter().next())?;
        crate::terminal_host::server::portable_grok_installation_root_for_launcher(
            &launcher,
            &environment,
        )
    }
}

pub(crate) fn resolve_grok_homes_for_host() -> Option<Vec<PathBuf>> {
    #[cfg(test)]
    {
        Some(Vec::new())
    }
    #[cfg(not(test))]
    {
        let home = crate::user_home::home_dir()?;
        let environment = std::env::vars();
        #[cfg(windows)]
        let environment = environment.chain([(
            "PATH".to_string(),
            crate::login_shell_environment::windows_program_search_path()
                .to_string_lossy()
                .into_owned(),
        )]);
        let environment = environment.collect::<BTreeMap<_, _>>();
        Some(resolve_grok_homes(None, &environment, &home))
    }
}

#[cfg(test)]
#[path = "grok_home_tests.rs"]
mod tests;
