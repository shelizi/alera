//! Where the user's own folders are. Everything here goes through this file,
//! because the Host edits agent settings below them: a test that reached the
//! real ones would remove the hooks of a running Alera. Windows ignores HOME
//! and USERPROFILE for these folders, so changing those protects nothing.
use std::path::PathBuf;

/// Another home for a Host that a test starts. Release builds ignore it.
#[cfg(any(test, debug_assertions, feature = "isolated-host-conformance"))]
const TEST_HOME: &str = "ALERA_TEST_HOME";

#[cfg(any(test, debug_assertions, feature = "isolated-host-conformance"))]
fn replaced() -> Option<PathBuf> {
    let named = std::env::var_os(TEST_HOME).filter(|home| !home.is_empty());
    #[cfg(test)]
    let named = named.or_else(|| {
        let folder = format!("alera-test-home-{}", std::process::id());
        Some(std::env::temp_dir().join(folder).into())
    });
    named.map(PathBuf::from)
}

#[cfg(not(any(test, debug_assertions, feature = "isolated-host-conformance")))]
fn replaced() -> Option<PathBuf> {
    None
}

/// Whether this process has to leave the agent settings of the user alone and
/// got no folder to use instead.
#[cfg(any(test, debug_assertions, feature = "isolated-host-conformance"))]
pub(crate) fn keeps_agent_settings() -> bool {
    let isolated = cfg!(any(test, feature = "isolated-host-conformance"))
        || std::env::var_os("ALERA_TEST_ISOLATED_HOST").is_some_and(|value| value == "1");
    isolated && std::env::var_os(TEST_HOME).is_none_or(|home| home.is_empty())
}

#[cfg(not(any(test, debug_assertions, feature = "isolated-host-conformance")))]
pub(crate) fn keeps_agent_settings() -> bool {
    false
}

#[allow(clippy::disallowed_methods)]
pub(crate) fn home_dir() -> Option<PathBuf> {
    replaced().or_else(dirs::home_dir)
}

#[allow(clippy::disallowed_methods)]
pub(crate) fn data_dir() -> Option<PathBuf> {
    replaced()
        .map(|home| home.join("AppData/Roaming"))
        .or_else(dirs::data_dir)
}

#[allow(clippy::disallowed_methods)]
pub(crate) fn data_local_dir() -> Option<PathBuf> {
    replaced()
        .map(|home| home.join("AppData/Local"))
        .or_else(dirs::data_local_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn a_test_never_gets_the_folders_of_the_user() {
        let real = dirs::home_dir().unwrap();
        for folder in [home_dir(), data_dir(), data_local_dir()] {
            let folder = folder.unwrap();
            for name in [".claude", ".codex", ".cursor", ".grok", ".gemini", ".vibe"] {
                assert_ne!(folder.join(name), real.join(name));
            }
        }
    }

    fn sources(folder: &std::path::Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                found.push(path);
            }
        }
    }

    #[test]
    fn nothing_else_looks_for_the_folders_of_the_user() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let (mut files, mut tests) = (Vec::new(), Vec::new());
        sources(&root.join("src"), &mut files);
        sources(&root.join("tests"), &mut tests);
        let direct = [concat!("dirs::", "home_dir"), concat!("dirs::", "data_")];
        for file in files.iter().filter(|file| !file.ends_with("user_home.rs")) {
            let text = std::fs::read_to_string(file).unwrap();
            assert!(!direct.iter().any(|name| text.contains(name)), "{}", file.display());
        }
        // A Host that a test starts needs a home of its own, or the build that
        // leaves the settings alone.
        for file in tests {
            let text = std::fs::read_to_string(&file).unwrap();
            let starts = text.contains("CARGO_BIN_EXE_alera");
            let own = ["ALERA_TEST_HOME", "TEST_HOME,", "ALERA_TEST_ISOLATED_HOST"];
            let own = own.iter().any(|name| text.contains(name));
            assert!(!starts || own, "{}", file.display());
        }
    }
}
